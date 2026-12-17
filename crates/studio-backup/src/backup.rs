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
use crate::record::{Archived, Run};
use crate::{copy, pg, store};

const ARCHIVE_PREFIX: &str = "studio-backup-";
const ARCHIVE_SUFFIX: &str = ".tar";

pub async fn backup(
    config: &Path,
    out: &Path,
    secrets: Option<&Path>,
    keep: Option<NonZeroUsize>,
    copy_to: Option<&Path>,
) -> Result<PathBuf, BackupError> {
    let source = BackupSource::load(config, secrets)?;
    let started = OffsetDateTime::now_utc();
    let result = archive(&source, out, copy_to).await;
    let finished = OffsetDateTime::now_utc();
    let run = Run {
        started,
        finished,
        result: result.as_ref().map_err(ToString::to_string),
    };
    if let Err(error) = store::record_run(&source.database_url, &run).await {
        eprintln!("studio-backup: this run could not be recorded for the portal: {error}");
    }
    let archived = result?;
    if let Some(keep) = keep {
        let removed = prune(out, keep)?;
        if let Err(error) = store::mark_removed(&source.database_url, &removed, finished).await {
            eprintln!(
                "studio-backup: the removed archives could not be marked for the portal: {error}"
            );
        }
        if let (Some(directory), Some(Ok(()))) = (copy_to, &archived.copy) {
            prune(directory, keep)?;
        }
    }
    let archive = out.join(&archived.name);
    match (copy_to, archived.copy) {
        (Some(directory), Some(Err(detail))) => Err(BackupError::Copy {
            archive,
            directory: directory.to_owned(),
            detail,
        }),
        _ => Ok(archive),
    }
}

async fn archive(
    source: &BackupSource,
    out: &Path,
    copy_to: Option<&Path>,
) -> Result<Archived, BackupError> {
    std::fs::create_dir_all(out).map_err(|source| BackupError::io(out, source))?;
    let staging = out.join(format!(".backup-{}", Uuid::new_v4().simple()));
    std::fs::create_dir(&staging).map_err(|source| BackupError::io(&staging, source))?;
    let result = build(source, out, &staging).await;
    let _ = std::fs::remove_dir_all(&staging);
    let built = result?;
    let copy_to = copy_to.map(Path::to_owned);
    tokio::task::spawn_blocking(move || {
        let size_bytes = std::fs::metadata(&built.archive)
            .map_err(|source| BackupError::io(&built.archive, source))?
            .len();
        let sha256 = sha256_file(&built.archive)?;
        let copy = copy_to.map(|directory| {
            copy::copy(&built.archive, &sha256, &directory).map_err(|error| error.to_string())
        });
        Ok(Archived {
            name: built.name,
            size_bytes,
            sha256,
            tables: built.tables,
            files: built.files,
            copy,
        })
    })
    .await
    .map_err(|error| BackupError::Task(error.to_string()))?
}

struct Built {
    archive: PathBuf,
    name: String,
    tables: usize,
    files: usize,
}

async fn build(source: &BackupSource, out: &Path, staging: &Path) -> Result<Built, BackupError> {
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
    let table_count = tables.len();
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
    let files = match packaged {
        Ok(files) => files,
        Err(error) => {
            let _ = std::fs::remove_file(&partial);
            return Err(error);
        }
    };
    std::fs::rename(&partial, &archive).map_err(|source| BackupError::io(&archive, source))?;
    Ok(Built {
        archive,
        name,
        tables: table_count,
        files,
    })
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
) -> Result<usize, BackupError> {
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
    Ok(manifest.files.len())
}

fn prune(out: &Path, keep: NonZeroUsize) -> Result<Vec<String>, BackupError> {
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
    let mut removed = Vec::new();
    for old in archives.into_iter().skip(keep.get()) {
        std::fs::remove_file(&old).map_err(|source| BackupError::io(&old, source))?;
        removed.extend(
            old.file_name()
                .map(|name| name.to_string_lossy().into_owned()),
        );
    }
    Ok(removed)
}
