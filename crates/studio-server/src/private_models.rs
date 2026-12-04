use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use studio_cluster::vllm::{RouterConfig, RouterTimeouts, TierRoute, VllmRouter};
use studio_gateway::PrivateModels;
use studio_models::Engines;
use studio_plugin::UserId;
use studio_ports::inference::{InferenceBackend, InferenceError, ModelId};
use studio_ports::value::SecretText;
use time::OffsetDateTime;
use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

pub struct PrivateEngines {
    engines: Engines,
    http: reqwest::Client,
}

impl PrivateEngines {
    pub fn new(engines: Engines) -> Result<Self, reqwest::Error> {
        Ok(Self {
            engines,
            http: reqwest::Client::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .build()?,
        })
    }
}

fn unavailable(error: impl std::fmt::Display) -> InferenceError {
    InferenceError::Unavailable(error.to_string())
}

#[async_trait]
impl PrivateModels for PrivateEngines {
    async fn owned(&self, owner: UserId) -> Result<Vec<ModelId>, InferenceError> {
        self.engines
            .running(owner.as_uuid(), OffsetDateTime::now_utc())
            .await
            .map_err(unavailable)?
            .into_iter()
            .map(|name| ModelId::new(name).map_err(unavailable))
            .collect()
    }

    async fn engine(
        &self,
        owner: UserId,
        model: &ModelId,
    ) -> Result<Option<Arc<dyn InferenceBackend>>, InferenceError> {
        if !Engines::is_private(model.as_str()) {
            return Ok(None);
        }
        let Some(engine) = self
            .engines
            .engine(owner.as_uuid(), model.as_str(), OffsetDateTime::now_utc())
            .await
            .map_err(unavailable)?
        else {
            return Ok(None);
        };
        let route = TierRoute {
            base_url: Url::parse(&engine.base_url).map_err(unavailable)?,
            key: SecretText::new(engine.api_key.expose()),
            embedding_models: Vec::new(),
            vision_models: Vec::new(),
        };
        let router = VllmRouter::new(
            self.http.clone(),
            RouterConfig {
                student: route.clone(),
                researcher: route,
                timeouts: RouterTimeouts::default(),
            },
        )
        .map_err(unavailable)?;
        Ok(Some(Arc::new(router)))
    }

    async fn withheld(&self, model: &ModelId) -> Result<bool, InferenceError> {
        self.engines
            .withheld(model.as_str())
            .await
            .map_err(unavailable)
    }
}
