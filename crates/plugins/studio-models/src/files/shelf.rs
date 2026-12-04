use std::fmt::Display;
use std::io;
use std::path::{Path, PathBuf};

use axum::body::Bytes;
use futures::{Stream, StreamExt};
use tokio::fs::{self, OpenOptions};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

const MAX_COMPONENT_CHARS: usize = 200;
const MAX_DEPTH: usize = 8;
const CONFIG_LIMIT: u64 = 4 * 1_024 * 1_024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPath(String);

impl ModelPath {
    pub fn new(path: &str) -> Option<Self> {
        let parts: Vec<&str> = path.split('/').collect();
        let fine = parts.len() <= MAX_DEPTH && parts.iter().all(|part| is_safe_component(part));
        fine.then(|| Self(parts.join("/")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_safe_component(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && part.chars().count() <= MAX_COMPONENT_CHARS
        && part.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '+' | '=')
        })
}

#[derive(Debug, thiserror::Error)]
pub enum Received {
    #[error("the file would be larger than the {expected} bytes it was announced with")]
    TooLarge { expected: u64 },
    #[error("the upload already has {held} bytes of this file; send the part that starts there")]
    WrongOffset { held: u64 },
    #[error("the file stopped arriving part-way: {0}")]
    Interrupted(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Clone, Debug)]
pub struct Shelf {
    root: PathBuf,
}

impl Shelf {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    pub fn sub_path(owner: Uuid, model: Uuid) -> String {
        format!("{}/{}", owner.simple(), model.simple())
    }

    pub fn folder(&self, owner: Uuid, model: Uuid) -> PathBuf {
        self.root
            .join(owner.simple().to_string())
            .join(model.simple().to_string())
    }

    pub fn file(&self, owner: Uuid, model: Uuid, path: &ModelPath) -> PathBuf {
        self.folder(owner, model).join(path.as_str())
    }

    pub async fn held(&self, target: &Path) -> io::Result<u64> {
        match fs::metadata(target).await {
            Ok(metadata) => Ok(metadata.len()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
            Err(error) => Err(error),
        }
    }

    pub async fn append<S, E>(
        &self,
        target: &Path,
        offset: u64,
        expected: u64,
        mut stream: S,
    ) -> Result<u64, Received>
    where
        S: Stream<Item = Result<Bytes, E>> + Unpin,
        E: Display,
    {
        let held = self.held(target).await?;
        if held != offset {
            return Err(Received::WrongOffset { held });
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).await?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(target)
            .await?;
        let mut total = held;
        let mut outcome = Ok(());
        while let Some(chunk) = stream.next().await {
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(error) => {
                    outcome = Err(Received::Interrupted(error.to_string()));
                    break;
                }
            };
            let size = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
            if total.saturating_add(size) > expected {
                outcome = Err(Received::TooLarge { expected });
                break;
            }
            file.write_all(&chunk).await?;
            total = total.saturating_add(size);
        }
        file.flush().await?;
        file.sync_all().await?;
        outcome.map(|()| total)
    }

    pub async fn config(&self, owner: Uuid, model: Uuid) -> io::Result<Option<Vec<u8>>> {
        let target = self.folder(owner, model).join("config.json");
        match fs::metadata(&target).await {
            Ok(metadata) if metadata.len() <= CONFIG_LIMIT => fs::read(target).await.map(Some),
            Ok(_) => Ok(None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub async fn remove(&self, owner: Uuid, model: Uuid) -> io::Result<()> {
        match fs::remove_dir_all(self.folder(owner, model)).await {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use futures::stream;

    use super::*;

    #[test]
    fn model_paths_stay_inside_the_model_folder() {
        assert!(ModelPath::new("config.json").is_some());
        assert!(ModelPath::new("model-00001-of-00004.safetensors").is_some());
        assert!(ModelPath::new("tokenizer/vocab.json").is_some());
        assert!(ModelPath::new("../escape").is_none());
        assert!(ModelPath::new("/etc/passwd").is_none());
        assert!(ModelPath::new(".git/config").is_none());
        assert!(ModelPath::new("a b.json").is_none());
        assert!(ModelPath::new("").is_none());
    }

    #[tokio::test]
    async fn parts_must_arrive_in_order_and_within_the_announced_size() -> Result<(), Box<dyn Error>>
    {
        let root = std::env::temp_dir().join(format!("models-{}", Uuid::now_v7().simple()));
        let shelf = Shelf::new(&root);
        let target = root.join("a/config.json");
        let part = |text: &'static str| {
            stream::iter([Ok::<_, io::Error>(Bytes::from_static(text.as_bytes()))])
        };

        assert_eq!(shelf.append(&target, 0, 10, part("01234")).await?, 5);
        assert!(matches!(
            shelf.append(&target, 0, 10, part("01234")).await,
            Err(Received::WrongOffset { held: 5 })
        ));
        assert!(matches!(
            shelf.append(&target, 5, 10, part("567890")).await,
            Err(Received::TooLarge { expected: 10 })
        ));
        assert_eq!(shelf.held(&target).await?, 5);
        assert_eq!(shelf.append(&target, 5, 10, part("56789")).await?, 10);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
