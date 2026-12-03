use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::BackupError;
use crate::manifest::KEY_FILE_NAME;

#[derive(Debug, Deserialize)]
struct StudioToml {
    database: DatabaseSection,
    blobs: BlobsSection,
    #[serde(default)]
    secret_store: Option<SecretStoreSection>,
}

#[derive(Debug, Deserialize)]
struct SecretStoreSection {
    key_file: PathBuf,
}

#[derive(Debug, Deserialize)]
struct DatabaseSection {
    url_file: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "adapter", rename_all = "snake_case")]
enum BlobsSection {
    Directory { root: PathBuf },
    Fake,
}

#[derive(Debug)]
pub struct BackupSource {
    pub config_file: PathBuf,
    pub secrets_root: Option<PathBuf>,
    pub database_url: String,
    pub blob_root: PathBuf,
    pub key_file: Option<PathBuf>,
}

impl BackupSource {
    pub fn load(path: &Path, secrets_root: Option<&Path>) -> Result<Self, BackupError> {
        let text = std::fs::read_to_string(path).map_err(|source| BackupError::io(path, source))?;
        let parsed: StudioToml = toml::from_str(&text).map_err(|error| BackupError::Config {
            path: path.to_owned(),
            message: format!("is not valid studio.toml: {error}"),
        })?;
        let BlobsSection::Directory { root } = parsed.blobs else {
            return Err(BackupError::Config {
                path: path.to_owned(),
                message: "uses the fake blob adapter, so there are no files to back up".to_owned(),
            });
        };
        let url_file = parsed.database.url_file;
        let database_url = std::fs::read_to_string(&url_file)
            .map_err(|source| BackupError::io(&url_file, source))?
            .trim()
            .to_owned();
        if database_url.is_empty() {
            return Err(BackupError::Config {
                path: url_file,
                message: "is empty; write the Postgres connection URL into it".to_owned(),
            });
        }
        let key_file = parsed.secret_store.map_or_else(
            || {
                path.parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(KEY_FILE_NAME)
            },
            |store| store.key_file,
        );
        Ok(Self {
            key_file: Some(key_file).filter(|key| key.is_file()),
            config_file: path.to_owned(),
            secrets_root: secrets_root.map(Path::to_owned),
            database_url,
            blob_root: root,
        })
    }
}
