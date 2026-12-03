use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::BackupError;

pub const MANIFEST_NAME: &str = "manifest.json";
pub const DUMP_NAME: &str = "database.dump";
pub const BLOBS_PREFIX: &str = "blobs/";
pub const CONFIG_NAME: &str = "config/studio.toml";
pub const SECRETS_PREFIX: &str = "secrets/";
pub const KEY_FILE_NAME: &str = "secret_store.key";
pub const KEY_NAME: &str = "config/secret_store.key";

#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub created_at: String,
    pub migration_version: i64,
    pub tables: BTreeMap<String, u64>,
    pub files: BTreeMap<String, String>,
}

pub fn sha256_file(path: &Path) -> Result<String, BackupError> {
    let mut file = File::open(path).map_err(|source| BackupError::io(path, source))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(|source| BackupError::io(path, source))?;
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn blob_files(root: &Path) -> Result<Vec<(String, PathBuf)>, BackupError> {
    let mut found = Vec::new();
    collect(root, "", &mut found)?;
    found.sort();
    Ok(found)
}

fn collect(
    directory: &Path,
    prefix: &str,
    found: &mut Vec<(String, PathBuf)>,
) -> Result<(), BackupError> {
    let entries =
        std::fs::read_dir(directory).map_err(|source| BackupError::io(directory, source))?;
    for entry in entries {
        let entry = entry.map_err(|source| BackupError::io(directory, source))?;
        let path = entry.path();
        let name = entry.file_name().into_string().map_err(|_| {
            BackupError::Archive(format!(
                "{} has a file name that is not UTF-8",
                path.display()
            ))
        })?;
        let file_type = entry
            .file_type()
            .map_err(|source| BackupError::io(&path, source))?;
        let relative = format!("{prefix}{name}");
        if file_type.is_dir() {
            collect(&path, &format!("{relative}/"), found)?;
        } else if file_type.is_file() {
            found.push((relative, path));
        } else {
            return Err(BackupError::Archive(format!(
                "{} is not a regular file or directory, so it cannot be backed up",
                path.display()
            )));
        }
    }
    Ok(())
}

pub fn read_manifest(archive: &Path) -> Result<Manifest, BackupError> {
    let file = File::open(archive).map_err(|source| BackupError::io(archive, source))?;
    let mut tarball = tar::Archive::new(file);
    let entries = tarball
        .entries()
        .map_err(|source| BackupError::io(archive, source))?;
    for entry in entries {
        let mut entry = entry.map_err(|source| BackupError::io(archive, source))?;
        let is_manifest = entry
            .path()
            .map_err(|source| BackupError::io(archive, source))?
            .to_str()
            == Some(MANIFEST_NAME);
        if is_manifest {
            let mut text = Vec::new();
            entry
                .read_to_end(&mut text)
                .map_err(|source| BackupError::io(archive, source))?;
            return serde_json::from_slice(&text).map_err(|error| {
                BackupError::Archive(format!("manifest.json is invalid: {error}"))
            });
        }
    }
    Err(BackupError::Archive(
        "it has no manifest.json; it is not a studio-backup archive or it is cut short".to_owned(),
    ))
}
