use studio_extension::client::{HostClient, HostError};

use crate::hours::Session;

const SESSIONS: &str = "sessions";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Host(#[from] HostError),
    #[error("a stored value has an unexpected shape: {0}")]
    Shape(#[from] serde_json::Error),
}

pub async fn sessions(host: &HostClient) -> Result<Vec<Session>, StoreError> {
    match host.get_value(SESSIONS).await? {
        Some(entry) => Ok(serde_json::from_value(entry.value)?),
        None => Ok(Vec::new()),
    }
}

pub async fn save_sessions(host: &HostClient, sessions: &[Session]) -> Result<(), StoreError> {
    host.put_value(SESSIONS, serde_json::to_value(sessions)?)
        .await?;
    Ok(())
}
