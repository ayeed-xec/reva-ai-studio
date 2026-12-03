use std::collections::BTreeMap;
use std::fs::File;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use sqlx::PgConnection;
use studio_auth::sealed::SealingKey;
use uuid::Uuid;

use crate::error::BackupError;
use crate::manifest::{
    BLOBS_PREFIX, CONFIG_NAME, DUMP_NAME, KEY_FILE_NAME, KEY_NAME, MANIFEST_NAME, Manifest,
    SECRETS_PREFIX, blob_files, read_manifest, sha256_file,
};
use crate::{pg, store};

#[derive(Clone, Debug)]
pub struct Targets {
    pub blobs: PathBuf,
    pub config_dir: Option<PathBuf>,
    pub secrets_dir: Option<PathBuf>,
}

pub async fn restore(
    archive: &Path,
    database_url: &str,
    targets: &Targets,
) -> Result<String, BackupError> {
    let mut connection = store::connect(database_url).await?;
    if store::table_count(&mut connection).await? > 0 {
        return Err(BackupError::NotEmpty(
            "The target database already holds tables. Restore into a new, empty database."
                .to_owned(),
        ));
    }
    ensure_empty_directory(&targets.blobs)?;
    for directory in [&targets.config_dir, &targets.secrets_dir]
        .into_iter()
        .flatten()
    {
        ensure_empty_directory(directory)?;
    }

    let parent = archive.parent().unwrap_or_else(|| Path::new("."));
    let staging = parent.join(format!(".restore-{}", Uuid::new_v4().simple()));
    std::fs::create_dir(&staging).map_err(|source| BackupError::io(&staging, source))?;
    let result = run(archive, database_url, targets, &staging, &mut connection).await;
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
    targets: &Targets,
    staging: &Path,
    connection: &mut PgConnection,
) -> Result<String, BackupError> {
    let key_file = targets
        .config_dir
        .as_ref()
        .map(|config| config.join(KEY_FILE_NAME));
    let (archive_path, staging_path, targets) =
        (archive.to_owned(), staging.to_owned(), targets.clone());
    let manifest = tokio::task::spawn_blocking(move || {
        let manifest = extract(&archive_path, &staging_path, &targets)?;
        compare_files(&manifest, &staging_path, &targets)?;
        Ok::<_, BackupError>(manifest)
    })
    .await
    .map_err(|error| BackupError::Task(error.to_string()))??;

    pg::restore(database_url, &staging.join(DUMP_NAME)).await?;
    compare_database(&manifest, connection).await?;
    if let Some(key) = key_file.filter(|_| manifest.files.contains_key(KEY_NAME)) {
        SealingKey::load(&key)?
            .opens_every_secret(&mut *connection)
            .await?;
    }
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

fn extract(archive: &Path, staging: &Path, targets: &Targets) -> Result<Manifest, BackupError> {
    let blobs = &targets.blobs;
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
        let mut private = false;
        let destination = if name == MANIFEST_NAME || name == DUMP_NAME {
            staging.join(&name)
        } else if name == CONFIG_NAME {
            private = true;
            held_by(&name, targets.config_dir.as_deref(), "--config-dir")?.join("studio.toml")
        } else if name == KEY_NAME {
            private = true;
            held_by(&name, targets.config_dir.as_deref(), "--config-dir")?.join(KEY_FILE_NAME)
        } else if let Some(relative) = name.strip_prefix(SECRETS_PREFIX) {
            private = true;
            safe_join(
                &name,
                held_by(&name, targets.secrets_dir.as_deref(), "--secrets-dir")?,
                relative,
            )?
        } else if let Some(relative) = name.strip_prefix(BLOBS_PREFIX) {
            safe_join(&name, blobs, relative)?
        } else {
            return Err(BackupError::Archive(format!("{name} is not expected here")));
        };
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).map_err(|source| BackupError::io(parent, source))?;
            if private {
                restrict(parent, 0o700)?;
            }
        }
        entry.unpack(&destination).map_err(io)?;
        if private {
            restrict(&destination, 0o600)?;
        }
    }
    let manifest_file = staging.join(MANIFEST_NAME);
    if !manifest_file.is_file() || !staging.join(DUMP_NAME).is_file() {
        return Err(BackupError::Archive(
            "it lacks manifest.json or database.dump; it is cut short".to_owned(),
        ));
    }
    read_manifest_file(&manifest_file)
}

fn held_by<'a>(name: &str, target: Option<&'a Path>, flag: &str) -> Result<&'a Path, BackupError> {
    target.ok_or_else(|| {
        BackupError::Archive(format!(
            "{name} is in the archive, so {flag} is needed to say where it goes"
        ))
    })
}

fn safe_join(name: &str, root: &Path, relative: &str) -> Result<PathBuf, BackupError> {
    let safe = Path::new(relative)
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    if !safe || relative.is_empty() {
        return Err(BackupError::Archive(format!("{name} is not a safe path")));
    }
    Ok(root.join(relative))
}

fn restrict(path: &Path, mode: u32) -> Result<(), BackupError> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|source| BackupError::io(path, source))
}

fn read_manifest_file(path: &Path) -> Result<Manifest, BackupError> {
    let text = std::fs::read(path).map_err(|source| BackupError::io(path, source))?;
    serde_json::from_slice(&text)
        .map_err(|error| BackupError::Archive(format!("manifest.json is invalid: {error}")))
}

fn compare_files(
    manifest: &Manifest,
    staging: &Path,
    targets: &Targets,
) -> Result<(), BackupError> {
    let mut problems = Vec::new();
    let mut found: BTreeMap<String, PathBuf> = blob_files(&targets.blobs)?
        .into_iter()
        .map(|(relative, path)| (format!("{BLOBS_PREFIX}{relative}"), path))
        .collect();
    if let Some(secrets) = targets
        .secrets_dir
        .as_ref()
        .filter(|directory| directory.is_dir())
    {
        for (relative, path) in blob_files(secrets)? {
            found.insert(format!("{SECRETS_PREFIX}{relative}"), path);
        }
    }
    if let Some(config) = targets
        .config_dir
        .as_ref()
        .filter(|directory| directory.is_dir())
    {
        found.insert(CONFIG_NAME.to_owned(), config.join("studio.toml"));
        let key = config.join(KEY_FILE_NAME);
        if key.is_file() {
            found.insert(KEY_NAME.to_owned(), key);
        }
    }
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
