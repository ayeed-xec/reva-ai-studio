use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant};

use sqlx::PgPool;
use studio_ports::inference::{InferenceBackend, ModelId, ModelInfo, ModelKind, Tier};
use studio_ports::labs::LabAccess;
use studio_ports::traces::{ModelTraces, NoTraces};
use tokio::sync::Mutex;

use crate::domain::{PerClass, Settings};
use crate::error::GatewayError;
use crate::private::{NoPrivateModels, PrivateModels};
use crate::scheduler::{Limits, Scheduler};
use crate::store;

const CONTEXT_FRESH_FOR: Duration = Duration::from_secs(60);
const OPENAI_PATH: &str = "/api/gateway/v1";

#[derive(Clone, Copy)]
struct Listed {
    at: Instant,
    context: Option<NonZeroU32>,
}

type KnownContexts = HashMap<ModelId, Listed>;

pub struct Gateway {
    pub inference: Arc<dyn InferenceBackend>,
    pub labs: Arc<dyn LabAccess>,
    pub private: Arc<dyn PrivateModels>,
    pub scheduler: Arc<Scheduler>,
    pub traces: Arc<dyn ModelTraces>,
    settings: RwLock<Option<Settings>>,
    loading: Mutex<()>,
    contexts: RwLock<KnownContexts>,
    address: OnceLock<String>,
}

impl Gateway {
    pub fn new(inference: Arc<dyn InferenceBackend>, labs: Arc<dyn LabAccess>) -> Self {
        Self::with_private(
            inference,
            labs,
            Arc::new(NoPrivateModels),
            Arc::new(NoTraces),
        )
    }

    pub fn with_private(
        inference: Arc<dyn InferenceBackend>,
        labs: Arc<dyn LabAccess>,
        private: Arc<dyn PrivateModels>,
        traces: Arc<dyn ModelTraces>,
    ) -> Self {
        Self {
            inference,
            labs,
            private,
            traces,
            scheduler: Scheduler::new(Limits {
                capacity: 0,
                per_user: 0,
                budget: Duration::ZERO,
                slots: PerClass::default(),
            }),
            settings: RwLock::new(None),
            loading: Mutex::new(()),
            contexts: RwLock::new(HashMap::new()),
            address: OnceLock::new(),
        }
    }

    pub fn serve_at(&self, studio: &str) {
        let address = format!("{}{OPENAI_PATH}", studio.trim_end_matches('/'));
        if self.address.set(address).is_err() {
            tracing::warn!("the gateway was given its public address more than once");
        }
    }

    pub fn address(&self) -> Option<String> {
        self.address.get().cloned()
    }

    pub async fn settings(&self, pool: &PgPool) -> Result<Settings, GatewayError> {
        if let Some(settings) = self.cached() {
            return Ok(settings);
        }
        let _loading = self.loading.lock().await;
        if let Some(settings) = self.cached() {
            return Ok(settings);
        }
        let settings = store::settings(pool).await?;
        self.apply(settings);
        Ok(settings)
    }

    pub fn apply(&self, settings: Settings) {
        *self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(settings);
        self.scheduler.reconfigure(Limits::from(settings));
    }

    pub async fn context_of(&self, tiers: &[Tier], model: &ModelId) -> Option<NonZeroU32> {
        if let Some(known) = self.known_context(model) {
            return known.context;
        }
        for &tier in tiers {
            let Ok(listed) = self.inference.models(tier).await else {
                continue;
            };
            if let Some(found) = self.remember(listed, model) {
                return found.context;
            }
        }
        None
    }

    fn remember(&self, listed: Vec<ModelInfo>, model: &ModelId) -> Option<Listed> {
        let at = Instant::now();
        let mut found = None;
        let mut contexts = self
            .contexts
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        for info in listed
            .into_iter()
            .filter(|info| info.kind == ModelKind::Chat)
        {
            let entry = Listed {
                at,
                context: info.context_tokens,
            };
            if info.id == *model {
                found = Some(entry);
            }
            contexts.insert(info.id, entry);
        }
        found
    }

    fn known_context(&self, model: &ModelId) -> Option<Listed> {
        self.contexts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(model)
            .filter(|listed| listed.at.elapsed() < CONTEXT_FRESH_FOR)
            .copied()
    }

    fn cached(&self) -> Option<Settings> {
        *self.settings.read().unwrap_or_else(PoisonError::into_inner)
    }
}
