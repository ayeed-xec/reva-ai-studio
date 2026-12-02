use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Component, Path};

use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::BackupError;
use crate::manifest::{
    BLOBS_PREFIX, DUMP_NAME, MANIFEST_NAME, Manifest, blob_files, read_manifest, sha256_file,
};
use crate::{pg, store};

pub async fn restore(
    archive: &Path,
    database_url: &str,
    blobs: &Path,
) -> Result<String, BackupError> {
    let mut connection = store::connect(database_url).await?;
    if store::table_count(&mut connection).await? > 0 {
        return Err(BackupError::NotEmpty(
            "The target database already holds tables. Restore into a new, empty database."
                .to_owned(),
        ));
    }
    ensure_empty_directory(blobs)?;

    let parent = archive.parent().unwrap_or_else(|| Path::new("."));
    let staging = parent.join(format!(".restore-{}", Uuid::new_v4().simple()));
    std::fs::create_dir(&staging).map_err(|source| BackupError::io(&staging, source))?;
    let result = run(archive, database_url, blobs, &staging, &mut connection).await;
    let _ = std::fs::remove_dir_all(&staging);
    result
}

pub async fn verify(archive: &Path, database_url: &str) -> Result<String, BackupError> {
    let manifest = read_manifest(archive)?;
    let mut connection = store::connect(database_url).await?;
    compare_database(&manifest, &mut connection).await?;
    Ok(format!(
        "{} tables match the manifest of {}.",
        manifest.tables.len(),
        archive.display()
    ))
}

async fn run(
    archive: &Path,
    database_url: &str,
    blobs: &Path,
    staging: &Path,
    connection: &mut PgConnection,
) -> Result<String, BackupError> {
    let (archive_path, staging_path, blobs_path) =
        (archive.to_owned(), staging.to_owned(), blobs.to_owned());
    let manifest = tokio::task::spawn_blocking(move || {
        let manifest = extract(&archive_path, &staging_path, &blobs_path)?;
        compare_files(&manifest, &staging_path, &blobs_path)?;
        Ok::<_, BackupError>(manifest)
    })
    .await
    .map_err(|error| BackupError::Task(error.to_string()))??;

    pg::restore(database_url, &staging.join(DUMP_NAME)).await?;
    compare_database(&manifest, connection).await?;
    Ok(format!(
        "Restored {} tables and {} files from {}; row counts and checksums match the manifest.",
        manifest.tables.len(),
        manifest.files.len().saturating_sub(1),
        archive.display()
    ))
}

fn ensure_empty_directory(directory: &Path) -> Result<(), BackupError> {
    match std::fs::read_dir(directory) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                return Err(BackupError::NotEmpty(format!(
                    "The blob directory {} is not empty. Restore into a new, empty directory.",
                    directory.display()
                )));
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(BackupError::io(directory, source)),
    }
}

fn extract(archive: &Path, staging: &Path, blobs: &Path) -> Result<Manifest, BackupError> {
    std::fs::create_dir_all(blobs).map_err(|source| BackupError::io(blobs, source))?;
    let file = File::open(archive).map_err(|source| BackupError::io(archive, source))?;
    let mut tarball = tar::Archive::new(file);
    let io = |source| BackupError::io(archive, source);
    for entry in tarball.entries().map_err(io)? {
        let mut entry = entry.map_err(io)?;
        let name = entry.path().map_err(io)?.to_string_lossy().into_owned();
        if !entry.header().entry_type().is_file() {
            return Err(BackupError::Archive(format!(
                "{name} is not a regular file"
            )));
        }
        let destination = if name == MANIFEST_NAME || name == DUMP_NAME {
            staging.join(&name)
        } else if let Some(relative) = name.strip_prefix(BLOBS_PREFIX) {
            let safe = Path::new(relative)
                .components()
                .all(|part| matches!(part, Component::Normal(_)));
            if !safe || relative.is_empty() {
                return Err(BackupError::Archive(format!("{name} is not a safe path")));
            }
            blobs.join(relative)
        } else {
            return Err(BackupError::Archive(format!("{name} is not expected here")));
        };
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).map_err(|source| BackupError::io(parent, source))?;
        }
        entry.unpack(&destination).map_err(io)?;
    }
    let manifest_file = staging.join(MANIFEST_NAME);
    if !manifest_file.is_file() || !staging.join(DUMP_NAME).is_file() {
        return Err(BackupError::Archive(
            "it lacks manifest.json or database.dump; it is cut short".to_owned(),
        ));
    }
    read_manifest_file(&manifest_file)
}

fn read_manifest_file(path: &Path) -> Result<Manifest, BackupError> {
    let text = std::fs::read(path).map_err(|source| BackupError::io(path, source))?;
    serde_json::from_slice(&text)
        .map_err(|error| BackupError::Archive(format!("manifest.json is invalid: {error}")))
}

fn compare_files(manifest: &Manifest, staging: &Path, blobs: &Path) -> Result<(), BackupError> {
    let mut problems = Vec::new();
    let mut found: BTreeMap<String, std::path::PathBuf> = blob_files(blobs)?
        .into_iter()
        .map(|(relative, path)| (format!("{BLOBS_PREFIX}{relative}"), path))
        .collect();
    found.insert(DUMP_NAME.to_owned(), staging.join(DUMP_NAME));
    for (name, expected) in &manifest.files {
        match found.remove(name) {
            None => problems.push(format!("file {name} is in the manifest but missing")),
            Some(path) => {
                if sha256_file(&path)? != *expected {
                    problems.push(format!("file {name} has a different checksum"));
                }
            }
        }
    }
    for name in found.keys() {
        problems.push(format!("file {name} is not in the manifest"));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(BackupError::Mismatch(problems))
    }
}

async fn compare_database(
    manifest: &Manifest,
    connection: &mut PgConnection,
) -> Result<(), BackupError> {
    let mut problems = Vec::new();
    let mut restored = store::row_counts(connection).await?;
    for (table, expected) in &manifest.tables {
        match restored.remove(table) {
            None => problems.push(format!("table {table} is in the manifest but missing")),
            Some(rows) if rows != *expected => problems.push(format!(
                "table {table} has {rows} rows; the manifest says {expected}"
            )),
            Some(_) => {}
        }
    }
    for table in restored.keys() {
        problems.push(format!("table {table} is not in the manifest"));
    }
    let version = store::migration_version(connection).await?;
    if version != manifest.migration_version {
        problems.push(format!(
            "migration version is {version}; the manifest says {}",
            manifest.migration_version
        ));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(BackupError::Mismatch(problems))
    }
}
