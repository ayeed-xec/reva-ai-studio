use std::collections::BTreeMap;
use std::fs::File;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::config::BackupSource;
use crate::error::BackupError;
use crate::manifest::{BLOBS_PREFIX, DUMP_NAME, MANIFEST_NAME, Manifest, blob_files, sha256_file};
use crate::{pg, store};

const ARCHIVE_PREFIX: &str = "studio-backup-";
const ARCHIVE_SUFFIX: &str = ".tar";

pub async fn backup(
    config: &Path,
    out: &Path,
    keep: Option<NonZeroUsize>,
) -> Result<PathBuf, BackupError> {
    let source = BackupSource::load(config)?;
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

    let created_at = now
        .format(&Rfc3339)
        .map_err(|error| BackupError::Task(error.to_string()))?;
    let name = format!("{ARCHIVE_PREFIX}{}{ARCHIVE_SUFFIX}", stamp(now));
    let archive = out.join(&name);
    let partial = out.join(format!(".{name}.partial"));
    let blob_root = source.blob_root.clone();
    let staging = staging.to_owned();
    let package_to = partial.clone();
    let packaged = tokio::task::spawn_blocking(move || {
        package(
            &package_to,
            &staging,
            &blob_root,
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

fn package(
    target: &Path,
    staging: &Path,
    blob_root: &Path,
    mut manifest: Manifest,
) -> Result<(), BackupError> {
    let dump = staging.join(DUMP_NAME);
    let blobs = blob_files(blob_root)?;
    manifest
        .files
        .insert(DUMP_NAME.to_owned(), sha256_file(&dump)?);
    for (relative, path) in &blobs {
        manifest
            .files
            .insert(format!("{BLOBS_PREFIX}{relative}"), sha256_file(path)?);
    }
    let manifest_file = staging.join(MANIFEST_NAME);
    let text = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| BackupError::Task(error.to_string()))?;
    std::fs::write(&manifest_file, text)
        .map_err(|source| BackupError::io(&manifest_file, source))?;

    let file = File::create(target).map_err(|source| BackupError::io(target, source))?;
    let mut builder = tar::Builder::new(file);
    let io = |source| BackupError::io(target, source);
    builder
        .append_path_with_name(&dump, DUMP_NAME)
        .map_err(io)?;
    for (relative, path) in &blobs {
        builder
            .append_path_with_name(path, format!("{BLOBS_PREFIX}{relative}"))
            .map_err(io)?;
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
