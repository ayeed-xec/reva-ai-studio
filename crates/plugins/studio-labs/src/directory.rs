use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use studio_ports::blobs::{BlobError, BlobKey, BlobStore};
use tokio::fs;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

pub struct DirectoryBlobStore {
    files: PathBuf,
    partial: PathBuf,
}

impl DirectoryBlobStore {
    pub fn new(root: &Path) -> Self {
        Self {
            files: root.join("files"),
            partial: root.join("partial"),
        }
    }

    fn path_of(&self, key: &BlobKey) -> PathBuf {
        key.as_str()
            .split('/')
            .fold(self.files.clone(), |path, segment| path.join(segment))
    }

    async fn stage(&self, bytes: &[u8]) -> Result<PathBuf, BlobError> {
        fs::create_dir_all(&self.partial)
            .await
            .map_err(|error| unavailable("create", &self.partial, &error))?;
        let staged = self.partial.join(Uuid::new_v4().simple().to_string());
        let mut file = fs::File::create_new(&staged)
            .await
            .map_err(|error| unavailable("create", &staged, &error))?;
        file.write_all(bytes)
            .await
            .map_err(|error| unavailable("write", &staged, &error))?;
        file.sync_all()
            .await
            .map_err(|error| unavailable("flush", &staged, &error))?;
        Ok(staged)
    }
}

fn unavailable(action: &str, path: &Path, error: &std::io::Error) -> BlobError {
    BlobError::Unavailable(format!("could not {action} {}: {error}", path.display()))
}

fn is_missing(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::NotFound | ErrorKind::IsADirectory | ErrorKind::NotADirectory
    )
}

#[async_trait]
impl BlobStore for DirectoryBlobStore {
    async fn put(&self, key: &BlobKey, bytes: Vec<u8>) -> Result<(), BlobError> {
        let target = self.path_of(key);
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder)
                .await
                .map_err(|error| unavailable("create", folder, &error))?;
        }
        let staged = self.stage(&bytes).await?;
        let linked = fs::hard_link(&staged, &target).await;
        if let Err(error) = fs::remove_file(&staged).await {
            tracing::warn!(path = %staged.display(), %error, "a staged lab file was not removed");
        }
        match linked {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                Err(BlobError::AlreadyExists(key.clone()))
            }
            Err(error) => Err(unavailable("store", &target, &error)),
        }
    }

    async fn get(&self, key: &BlobKey) -> Result<Vec<u8>, BlobError> {
        let path = self.path_of(key);
        fs::read(&path).await.map_err(|error| {
            if is_missing(&error) {
                BlobError::NotFound(key.clone())
            } else {
                unavailable("read", &path, &error)
            }
        })
    }

    async fn delete(&self, key: &BlobKey) -> Result<(), BlobError> {
        let path = self.path_of(key);
        match fs::remove_file(&path).await {
            Err(error) if !is_missing(&error) => Err(unavailable("remove", &path, &error)),
            _ => Ok(()),
        }
    }

    async fn list(&self, prefix: &BlobKey) -> Result<Vec<BlobKey>, BlobError> {
        let mut keys = Vec::new();
        let mut folders = vec![(self.path_of(prefix), prefix.clone())];
        while let Some((folder, folder_key)) = folders.pop() {
            let mut entries = match fs::read_dir(&folder).await {
                Ok(entries) => entries,
                Err(error) if is_missing(&error) => continue,
                Err(error) => return Err(unavailable("list", &folder, &error)),
            };
            while let Some(entry) = entries
                .next_entry()
                .await
                .map_err(|error| unavailable("list", &folder, &error))?
            {
                let key = folder_key
                    .join(&entry.file_name().to_string_lossy())
                    .map_err(|error| BlobError::Unavailable(error.to_string()))?;
                let kind = entry
                    .file_type()
                    .await
                    .map_err(|error| unavailable("inspect", &entry.path(), &error))?;
                if kind.is_dir() {
                    folders.push((entry.path(), key));
                } else {
                    keys.push(key);
                }
            }
        }
        keys.sort();
        Ok(keys)
    }
}
