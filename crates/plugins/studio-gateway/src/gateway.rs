use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use sqlx::PgPool;
use studio_ports::inference::InferenceBackend;
use studio_ports::labs::LabAccess;
use studio_ports::traces::{ModelTraces, NoTraces};
use tokio::sync::Mutex;

use crate::domain::{PerClass, Settings};
use crate::error::GatewayError;
use crate::private::{NoPrivateModels, PrivateModels};
use crate::scheduler::{Limits, Scheduler};
use crate::store;

pub struct Gateway {
    pub inference: Arc<dyn InferenceBackend>,
    pub labs: Arc<dyn LabAccess>,
    pub private: Arc<dyn PrivateModels>,
    pub scheduler: Arc<Scheduler>,
    pub traces: Arc<dyn ModelTraces>,
    settings: RwLock<Option<Settings>>,
    loading: Mutex<()>,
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
        }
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

    fn cached(&self) -> Option<Settings> {
        *self.settings.read().unwrap_or_else(PoisonError::into_inner)
    }
}
