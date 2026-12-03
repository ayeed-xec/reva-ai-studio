use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::num::NonZeroUsize;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::config::BackupSource;
use crate::error::BackupError;
use studio_auth::sealed::SealingKey;

use crate::manifest::{
    BLOBS_PREFIX, CONFIG_NAME, DUMP_NAME, KEY_NAME, MANIFEST_NAME, Manifest, SECRETS_PREFIX,
    blob_files, sha256_file,
};
use crate::{pg, store};

const ARCHIVE_PREFIX: &str = "studio-backup-";
const ARCHIVE_SUFFIX: &str = ".tar";

pub async fn backup(
    config: &Path,
    out: &Path,
    secrets: Option<&Path>,
    keep: Option<NonZeroUsize>,
) -> Result<PathBuf, BackupError> {
    let source = BackupSource::load(config, secrets)?;
    std::fs::create_dir_all(out).map_err(|source| BackupError::io(out, source))?;
    let staging = out.join(format!(".backup-{}", Uuid::new_v4().simple()));
    std::fs::create_dir(&staging).map_err(|source| BackupError::io(&staging, source))?;
    let result = build(&source, out, &staging).await;
    let _ = std::fs::remove_dir_all(&staging);
    let archive = result?;
    if let Some(keep) = keep {
        prune(out, keep)?;
    }
    Ok(archive)
}

async fn build(source: &BackupSource, out: &Path, staging: &Path) -> Result<PathBuf, BackupError> {
    let now = OffsetDateTime::now_utc();
    let dump = staging.join(DUMP_NAME);
    let mut connection = store::connect(&source.database_url).await?;
    let snapshot = store::begin_snapshot(&mut connection).await?;
    pg::dump(&source.database_url, &snapshot, &dump).await?;
    let tables = store::row_counts(&mut connection).await?;
    let migration_version = store::migration_version(&mut connection).await?;
    store::end_snapshot(&mut connection).await?;
    if let Some(key) = &source.key_file {
        SealingKey::load(key)?
            .opens_every_secret(&mut connection)
            .await?;
    }

    let created_at = now
        .format(&Rfc3339)
        .map_err(|error| BackupError::Task(error.to_string()))?;
    let name = format!("{ARCHIVE_PREFIX}{}{ARCHIVE_SUFFIX}", stamp(now));
    let archive = out.join(&name);
    let partial = out.join(format!(".{name}.partial"));
    let sources = Sources {
        blob_root: source.blob_root.clone(),
        config_file: source.config_file.clone(),
        secrets_root: source.secrets_root.clone(),
        key_file: source.key_file.clone(),
    };
    let staging = staging.to_owned();
    let package_to = partial.clone();
    let packaged = tokio::task::spawn_blocking(move || {
        package(
            &package_to,
            &staging,
            &sources,
            Manifest {
                created_at,
                migration_version,
                tables,
                files: BTreeMap::new(),
            },
        )
    })
    .await
    .map_err(|error| BackupError::Task(error.to_string()))?;
    if let Err(error) = packaged {
        let _ = std::fs::remove_file(&partial);
        return Err(error);
    }
    std::fs::rename(&partial, &archive).map_err(|source| BackupError::io(&archive, source))?;
    Ok(archive)
}

fn stamp(now: OffsetDateTime) -> String {
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

struct Sources {
    blob_root: PathBuf,
    config_file: PathBuf,
    secrets_root: Option<PathBuf>,
    key_file: Option<PathBuf>,
}

fn package(
    target: &Path,
    staging: &Path,
    sources: &Sources,
    mut manifest: Manifest,
) -> Result<(), BackupError> {
    let dump = staging.join(DUMP_NAME);
    let blobs = blob_files(&sources.blob_root)?;
    let secrets = match &sources.secrets_root {
        Some(root) => blob_files(root)?,
        None => Vec::new(),
    };
    manifest
        .files
        .insert(DUMP_NAME.to_owned(), sha256_file(&dump)?);
    manifest
        .files
        .insert(CONFIG_NAME.to_owned(), sha256_file(&sources.config_file)?);
    for (relative, path) in &blobs {
        manifest
            .files
            .insert(format!("{BLOBS_PREFIX}{relative}"), sha256_file(path)?);
    }
    for (relative, path) in &secrets {
        manifest
            .files
            .insert(format!("{SECRETS_PREFIX}{relative}"), sha256_file(path)?);
    }
    if let Some(key) = &sources.key_file {
        manifest
            .files
            .insert(KEY_NAME.to_owned(), sha256_file(key)?);
    }
    let manifest_file = staging.join(MANIFEST_NAME);
    let text = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| BackupError::Task(error.to_string()))?;
    std::fs::write(&manifest_file, text)
        .map_err(|source| BackupError::io(&manifest_file, source))?;

    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(target)
        .map_err(|source| BackupError::io(target, source))?;
    let mut builder = tar::Builder::new(file);
    let io = |source| BackupError::io(target, source);
    builder
        .append_path_with_name(&dump, DUMP_NAME)
        .map_err(io)?;
    builder
        .append_path_with_name(&sources.config_file, CONFIG_NAME)
        .map_err(io)?;
    for (relative, path) in &blobs {
        builder
            .append_path_with_name(path, format!("{BLOBS_PREFIX}{relative}"))
            .map_err(io)?;
    }
    for (relative, path) in &secrets {
        builder
            .append_path_with_name(path, format!("{SECRETS_PREFIX}{relative}"))
            .map_err(io)?;
    }
    if let Some(key) = &sources.key_file {
        builder.append_path_with_name(key, KEY_NAME).map_err(io)?;
    }
    builder
        .append_path_with_name(&manifest_file, MANIFEST_NAME)
        .map_err(io)?;
    builder.into_inner().map_err(io)?;
    Ok(())
}

fn prune(out: &Path, keep: NonZeroUsize) -> Result<(), BackupError> {
    let mut archives: Vec<PathBuf> = std::fs::read_dir(out)
        .map_err(|source| BackupError::io(out, source))?
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(ARCHIVE_PREFIX) && name.ends_with(ARCHIVE_SUFFIX)
        })
        .map(|entry| entry.path())
        .collect();
    archives.sort();
    archives.reverse();
    for old in archives.into_iter().skip(keep.get()) {
        std::fs::remove_file(&old).map_err(|source| BackupError::io(&old, source))?;
    }
    Ok(())
}
