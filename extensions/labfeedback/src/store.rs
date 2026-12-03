use serde::Serialize;
use serde::de::DeserializeOwned;
use studio_extension::client::{HostClient, HostError};

use crate::feedback::{Feedback, Lab};

const LABS: &str = "labs";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Host(#[from] HostError),
    #[error("a stored value has an unexpected shape: {0}")]
    Shape(#[from] serde_json::Error),
}

fn feedback_key(lab_id: &str) -> String {
    format!("feedback.{lab_id}")
}

async fn read<T: DeserializeOwned + Default>(
    host: &HostClient,
    key: &str,
) -> Result<T, StoreError> {
    match host.get_value(key).await? {
        Some(entry) => Ok(serde_json::from_value(entry.value)?),
        None => Ok(T::default()),
    }
}

async fn write<T: Serialize>(host: &HostClient, key: &str, value: &T) -> Result<(), StoreError> {
    host.put_value(key, serde_json::to_value(value)?).await?;
    Ok(())
}

pub async fn labs(host: &HostClient) -> Result<Vec<Lab>, StoreError> {
    read(host, LABS).await
}

pub async fn save_labs(host: &HostClient, labs: &[Lab]) -> Result<(), StoreError> {
    write(host, LABS, &labs).await
}

pub async fn feedback(host: &HostClient, lab_id: &str) -> Result<Vec<Feedback>, StoreError> {
    read(host, &feedback_key(lab_id)).await
}

pub async fn save_feedback(
    host: &HostClient,
    lab_id: &str,
    responses: &[Feedback],
) -> Result<(), StoreError> {
    write(host, &feedback_key(lab_id), &responses).await
}
