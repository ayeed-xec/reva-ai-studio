use studio_extension::client::{HostClient, HostError};

use crate::notice::Notice;

const NOTICES: &str = "notices";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Host(#[from] HostError),
    #[error("a stored value has an unexpected shape: {0}")]
    Shape(#[from] serde_json::Error),
}

pub async fn notices(host: &HostClient) -> Result<Vec<Notice>, StoreError> {
    match host.get_value(NOTICES).await? {
        Some(entry) => Ok(serde_json::from_value(entry.value)?),
        None => Ok(Vec::new()),
    }
}

pub async fn save_notices(host: &HostClient, notices: &[Notice]) -> Result<(), StoreError> {
    host.put_value(NOTICES, serde_json::to_value(notices)?)
        .await?;
    Ok(())
}
