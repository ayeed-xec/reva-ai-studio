use std::sync::Arc;

use async_trait::async_trait;
use studio_plugin::UserId;
use studio_ports::inference::{InferenceBackend, InferenceError, ModelId};

#[async_trait]
pub trait PrivateModels: Send + Sync {
    async fn owned(&self, owner: UserId) -> Result<Vec<ModelId>, InferenceError>;

    async fn engine(
        &self,
        owner: UserId,
        model: &ModelId,
    ) -> Result<Option<Arc<dyn InferenceBackend>>, InferenceError>;

    async fn withheld(&self, model: &ModelId) -> Result<bool, InferenceError>;
}

pub struct NoPrivateModels;

#[async_trait]
impl PrivateModels for NoPrivateModels {
    async fn owned(&self, _owner: UserId) -> Result<Vec<ModelId>, InferenceError> {
        Ok(Vec::new())
    }

    async fn engine(
        &self,
        _owner: UserId,
        _model: &ModelId,
    ) -> Result<Option<Arc<dyn InferenceBackend>>, InferenceError> {
        Ok(None)
    }

    async fn withheld(&self, _model: &ModelId) -> Result<bool, InferenceError> {
        Ok(false)
    }
}
