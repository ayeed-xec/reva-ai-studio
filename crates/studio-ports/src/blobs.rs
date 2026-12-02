//! Files kept by REVA AI Studio: lab bundles, submissions, executed notebooks.

use async_trait::async_trait;
use thiserror::Error;

use crate::value::{InvalidValue, text_value};

/// Stores immutable files under slash-separated keys.
///
/// A key is written once; storing to an existing key is refused, so a
/// published lab version or a submission cannot change underneath its
/// readers. Deleting a missing key succeeds.
///
/// ```
/// use studio_ports::blobs::{BlobKey, BlobStore};
/// use studio_ports::fakes::InMemoryBlobStore;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let blobs = InMemoryBlobStore::new();
/// let key = BlobKey::new("submissions/lab-4/r23cs0412.ipynb")?;
/// blobs.put(&key, b"{}".to_vec()).await?;
/// assert_eq!(blobs.get(&key).await?, b"{}");
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait BlobStore: Send + Sync {
    /// Stores `bytes` at `key`, which must not exist yet.
    async fn put(&self, key: &BlobKey, bytes: Vec<u8>) -> Result<(), BlobError>;

    /// Reads the file at `key`.
    async fn get(&self, key: &BlobKey) -> Result<Vec<u8>, BlobError>;

    /// Removes the file at `key`, if there is one.
    async fn delete(&self, key: &BlobKey) -> Result<(), BlobError>;

    /// Lists the keys under the folder `prefix`, sorted.
    async fn list(&self, prefix: &BlobKey) -> Result<Vec<BlobKey>, BlobError>;
}

/// A slash-separated file key. Each segment is non-empty, is not `.` or `..`,
/// and uses only ASCII letters, digits, `.`, `-` and `_`; the whole key is at
/// most 512 characters. A local directory adapter can therefore join it to
/// its root without leaving it.
///
/// ```
/// use studio_ports::blobs::BlobKey;
///
/// assert!(BlobKey::new("labs/rag-basics/v1/checks.py").is_ok());
/// assert!(BlobKey::new("labs/../secrets").is_err());
/// assert!(BlobKey::new("/etc/passwd").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlobKey(String);

impl BlobKey {
    /// Accepts a key that follows the rules above.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] naming the rule `value` breaks.
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        if value.len() > 512 {
            return Err(InvalidValue::new(
                "file key",
                value,
                "it must be at most 512 characters",
            ));
        }
        if !value.split('/').all(is_valid_segment) {
            return Err(InvalidValue::new(
                "file key",
                value,
                "each '/'-separated part must be non-empty, not '.' or '..', and use only letters, digits, '.', '-' and '_'",
            ));
        }
        Ok(Self(value))
    }

    /// Appends one segment to the key.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] when the result would not be a valid key.
    pub fn join(&self, segment: &str) -> Result<Self, InvalidValue> {
        Self::new(format!("{}/{segment}", self.0))
    }

    /// Whether this key lies inside the folder `prefix`, comparing whole
    /// segments, so `labs/a/x` is inside `labs/a` but `labs/ab/x` is not.
    #[must_use]
    pub fn is_within(&self, prefix: &BlobKey) -> bool {
        self.0
            .strip_prefix(prefix.as_str())
            .is_some_and(|rest| rest.starts_with('/'))
    }
}

text_value!(BlobKey);

fn is_valid_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

/// Why a file operation failed.
///
/// ```
/// use studio_ports::blobs::{BlobError, BlobKey};
///
/// let error = BlobError::AlreadyExists(BlobKey::new("labs/a/v1/bundle.zip")?);
/// assert!(error.to_string().contains("new version"));
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BlobError {
    /// Nothing is stored at the key.
    #[error("no file is stored at `{0}`")]
    NotFound(BlobKey),
    /// A file is already stored at the key.
    #[error("a file is already stored at `{0}`; stored files never change, so save a new version")]
    AlreadyExists(BlobKey),
    /// The storage itself failed.
    #[error("the file store could not be used ({0}); ask an administrator to check the disk")]
    Unavailable(String),
}
