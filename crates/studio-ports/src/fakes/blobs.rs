use std::collections::BTreeMap;
use std::sync::Mutex;

use async_trait::async_trait;

use super::{Faults, lock};
use crate::blobs::{BlobError, BlobKey, BlobStore};

/// A file store kept in memory.
///
/// ```
/// use studio_ports::blobs::{BlobError, BlobKey, BlobStore};
/// use studio_ports::fakes::InMemoryBlobStore;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let blobs = InMemoryBlobStore::new();
/// blobs.faults().fail_every_call(BlobError::Unavailable("disk full".to_owned()));
/// let key = BlobKey::new("labs/a/v1/bundle.zip")?;
/// assert!(blobs.put(&key, Vec::new()).await.is_err());
/// # Ok(())
/// # }
/// ```
pub struct InMemoryBlobStore {
    files: Mutex<BTreeMap<BlobKey, Vec<u8>>>,
    faults: Faults<BlobError>,
}

impl InMemoryBlobStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self {
            files: Mutex::new(BTreeMap::new()),
            faults: Faults::new(),
        }
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<BlobError> {
        &self.faults
    }
}

impl Default for InMemoryBlobStore {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl BlobStore for InMemoryBlobStore {
    async fn put(&self, key: &BlobKey, bytes: Vec<u8>) -> Result<(), BlobError> {
        self.faults.admit().await?;
        let mut files = lock(&self.files);
        if files.contains_key(key) {
            return Err(BlobError::AlreadyExists(key.clone()));
        }
        files.insert(key.clone(), bytes);
        Ok(())
    }

    async fn get(&self, key: &BlobKey) -> Result<Vec<u8>, BlobError> {
        self.faults.admit().await?;
        lock(&self.files)
            .get(key)
            .cloned()
            .ok_or_else(|| BlobError::NotFound(key.clone()))
    }

    async fn delete(&self, key: &BlobKey) -> Result<(), BlobError> {
        self.faults.admit().await?;
        lock(&self.files).remove(key);
        Ok(())
    }

    async fn list(&self, prefix: &BlobKey) -> Result<Vec<BlobKey>, BlobError> {
        self.faults.admit().await?;
        Ok(lock(&self.files)
            .keys()
            .filter(|key| key.is_within(prefix))
            .cloned()
            .collect())
    }
}
