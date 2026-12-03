use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;

use crate::sealed::SecretStoreError;
use crate::user::UserId;

pub struct SecretString(Box<str>);

#[derive(Debug, Deserialize)]
#[serde(from = "PathBuf")]
pub enum Credential {
    File(PathBuf),
    Stored(SecretString),
}

impl Credential {
    pub fn read(&self) -> Result<SecretString, SecretFileError> {
        match self {
            Self::File(path) => SecretString::from_file(path),
            Self::Stored(secret) => Ok(SecretString::new(secret.expose())),
        }
    }
}

impl From<PathBuf> for Credential {
    fn from(path: PathBuf) -> Self {
        Self::File(path)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SecretStamp {
    #[serde(with = "time::serde::rfc3339")]
    pub set_at: OffsetDateTime,
    pub set_by: String,
}

#[async_trait]
pub trait SecretSource: Send + Sync {
    async fn read(&self, name: &str) -> Result<Option<SecretString>, SecretStoreError>;

    async fn stamp(&self, name: &str) -> Result<Option<SecretStamp>, SecretStoreError>;

    async fn write(
        &self,
        name: &str,
        value: &SecretString,
        by: UserId,
        now: OffsetDateTime,
    ) -> Result<(), SecretStoreError>;

    async fn delete(&self, name: &str) -> Result<(), SecretStoreError>;
}

impl SecretString {
    pub fn new(value: impl Into<Box<str>>) -> Self {
        Self(value.into())
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn from_file(path: &Path) -> Result<Self, SecretFileError> {
        let unreadable = |source| SecretFileError::Unreadable {
            path: path.to_path_buf(),
            source,
        };
        let metadata = fs::metadata(path).map_err(unreadable)?;
        if is_readable_by_everyone(&metadata) {
            return Err(SecretFileError::ReadableByEveryone {
                path: path.to_path_buf(),
            });
        }
        let contents = fs::read_to_string(path).map_err(unreadable)?;
        let value = contents.trim_end_matches(['\n', '\r']);
        if value.is_empty() {
            return Err(SecretFileError::Empty {
                path: path.to_path_buf(),
            });
        }
        Ok(Self::new(value))
    }
}

impl<'de> Deserialize<'de> for SecretString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self::new)
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretString([redacted])")
    }
}

fn is_readable_by_everyone(metadata: &fs::Metadata) -> bool {
    metadata.permissions().mode() & 0o004 != 0
}

#[derive(Debug, thiserror::Error)]
pub enum SecretFileError {
    #[error("cannot read the secret file {}: {source}", path.display())]
    Unreadable { path: PathBuf, source: io::Error },
    #[error("the secret file {} is empty; write the secret into it", path.display())]
    Empty { path: PathBuf },
    #[error(
        "the secret file {} can be read by every user on this host; remove that access with `chmod o-r`",
        path.display()
    )]
    ReadableByEveryone { path: PathBuf },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_never_contains_the_value() {
        let secret = SecretString::new("hunter2-fixture");

        assert_eq!(format!("{secret:?}"), "SecretString([redacted])");
    }
}
