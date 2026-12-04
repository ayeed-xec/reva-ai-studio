use std::fmt::Display;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use axum::body::Bytes;
use futures::{Stream, StreamExt};
use tokio::fs::{self, File, OpenOptions};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use uuid::Uuid;

const INCOMING: &str = ".incoming";
const ARCHIVE_CHUNK: usize = 256 * 1_024;
const ARCHIVE_QUEUE: usize = 8;
const MAX_COMPONENT_CHARS: usize = 200;
const MAX_DEPTH: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RelativePath(String);

impl RelativePath {
    pub(crate) fn new(path: &str) -> Option<Self> {
        let parts: Vec<&str> = path.split('/').collect();
        let fine = parts.len() <= MAX_DEPTH && parts.iter().all(|part| is_safe_component(part));
        fine.then(|| Self(parts.join("/")))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_safe_component(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && part.chars().count() <= MAX_COMPONENT_CHARS
        && !part
            .chars()
            .any(|character| character.is_control() || matches!(character, '\\' | '/' | ':'))
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Received {
    #[error("the file is larger than {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("a file named {0} is already in this upload")]
    Duplicate(String),
    #[error("the file stopped arriving part-way: {0}")]
    Interrupted(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StoredFile {
    pub(crate) path: String,
    pub(crate) bytes: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct Shelf {
    root: PathBuf,
}

impl Shelf {
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    pub(crate) fn staging(&self, upload: Uuid) -> PathBuf {
        self.root.join(INCOMING).join(upload.to_string())
    }

    pub(crate) fn folder(&self, folder: &str) -> PathBuf {
        self.root.join(folder)
    }

    pub(crate) async fn open_staging(&self, upload: Uuid) -> io::Result<()> {
        fs::create_dir_all(self.staging(upload)).await
    }

    pub(crate) async fn receive<S, E>(
        &self,
        upload: Uuid,
        path: &RelativePath,
        mut stream: S,
        limit: u64,
    ) -> Result<u64, Received>
    where
        S: Stream<Item = Result<Bytes, E>> + Unpin,
        E: Display,
    {
        let target = self.staging(upload).join(path.as_str());
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).await?;
        }
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .await
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(Received::Duplicate(path.as_str().to_owned()));
            }
            Err(error) => return Err(error.into()),
        };
        let written = copy_into(&mut file, &mut stream, limit).await;
        drop(file);
        if written.is_err() {
            let _ = fs::remove_file(&target).await;
        }
        written
    }

    pub(crate) async fn discard(&self, upload: Uuid) -> io::Result<()> {
        remove_tree(&self.staging(upload)).await
    }

    pub(crate) async fn settle(&self, upload: Uuid, folder: &str) -> io::Result<()> {
        let target = self.folder(folder);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).await?;
        }
        fs::rename(self.staging(upload), target).await
    }

    pub(crate) async fn unsettle(&self, upload: Uuid, folder: &str) -> io::Result<()> {
        fs::rename(self.folder(folder), self.staging(upload)).await
    }

    pub(crate) async fn remove_dataset(&self, dataset: Uuid) -> io::Result<()> {
        remove_tree(&self.root.join(dataset.to_string())).await
    }

    pub(crate) async fn listing(&self, folder: PathBuf) -> io::Result<Vec<StoredFile>> {
        tokio::task::spawn_blocking(move || list(&folder))
            .await
            .map_err(io::Error::other)?
    }

    pub(crate) fn archive(&self, folder: &str) -> impl Stream<Item = io::Result<Bytes>> + use<> {
        let source = self.folder(folder);
        let (sender, receiver) = mpsc::channel(ARCHIVE_QUEUE);
        tokio::task::spawn_blocking(move || {
            let mut chunks = Chunks {
                sender: sender.clone(),
                buffer: Vec::with_capacity(ARCHIVE_CHUNK),
            };
            if let Err(error) = write_archive(&source, &mut chunks) {
                let _ = sender.blocking_send(Err(error));
            }
        });
        futures::stream::unfold(receiver, |mut receiver| async move {
            receiver.recv().await.map(|chunk| (chunk, receiver))
        })
    }

    pub(crate) async fn read_small(
        &self,
        file: PathBuf,
        limit: u64,
    ) -> io::Result<Option<Vec<u8>>> {
        let size = fs::metadata(&file).await?.len();
        if size > limit {
            return Ok(None);
        }
        fs::read(file).await.map(Some)
    }
}

async fn copy_into<S, E>(file: &mut File, stream: &mut S, limit: u64) -> Result<u64, Received>
where
    S: Stream<Item = Result<Bytes, E>> + Unpin,
    E: Display,
{
    let mut total: u64 = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| Received::Interrupted(error.to_string()))?;
        total = total.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
        if total > limit {
            return Err(Received::TooLarge { limit });
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    file.sync_all().await?;
    Ok(total)
}

struct Chunks {
    sender: mpsc::Sender<io::Result<Bytes>>,
    buffer: Vec<u8>,
}

impl Chunks {
    fn send(&mut self) -> io::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let chunk = Bytes::from(std::mem::replace(
            &mut self.buffer,
            Vec::with_capacity(ARCHIVE_CHUNK),
        ));
        self.sender
            .blocking_send(Ok(chunk))
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the reader went away"))
    }
}

impl Write for Chunks {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(bytes);
        if self.buffer.len() >= ARCHIVE_CHUNK {
            self.send()?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.send()
    }
}

fn write_archive(source: &Path, chunks: &mut Chunks) -> io::Result<()> {
    if !source.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the dataset folder is missing",
        ));
    }
    let mut builder = tar::Builder::new(&mut *chunks);
    builder.follow_symlinks(false);
    builder.mode(tar::HeaderMode::Deterministic);
    builder.append_dir_all(".", source)?;
    builder.finish()?;
    drop(builder);
    chunks.flush()
}

async fn remove_tree(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn list(folder: &Path) -> io::Result<Vec<StoredFile>> {
    let mut found = Vec::new();
    let mut pending = vec![(folder.to_path_buf(), String::new())];
    while let Some((directory, prefix)) = pending.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push((entry.path(), path));
            } else if kind.is_file() {
                found.push(StoredFile {
                    path,
                    bytes: entry.metadata()?.len(),
                });
            }
        }
    }
    found.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::io;

    use axum::body::Bytes;
    use futures::stream;
    use uuid::Uuid;

    use futures::StreamExt;

    use super::{Received, RelativePath, Shelf};

    #[test]
    fn relative_paths_stay_inside_the_upload() {
        assert!(RelativePath::new("train.csv").is_some());
        assert!(RelativePath::new("images/cat 1.png").is_some());
        assert!(RelativePath::new("../escape").is_none());
        assert!(RelativePath::new("/etc/passwd").is_none());
        assert!(RelativePath::new(".hidden").is_none());
        assert!(RelativePath::new("a\\b").is_none());
    }

    #[tokio::test]
    async fn a_file_over_the_limit_is_refused_and_removed() -> Result<(), Box<dyn Error>> {
        let root = std::env::temp_dir().join(format!("datasets-{}", Uuid::now_v7()));
        let shelf = Shelf::new(&root);
        let upload = Uuid::now_v7();
        shelf.open_staging(upload).await?;
        let path = RelativePath::new("big.csv").ok_or("path")?;
        let chunks = stream::iter([
            Ok::<_, io::Error>(Bytes::from_static(b"0123456789")),
            Ok(Bytes::from_static(b"0123456789")),
        ]);

        let received = shelf.receive(upload, &path, chunks, 15).await;

        assert!(matches!(received, Err(Received::TooLarge { limit: 15 })));
        assert!(!shelf.staging(upload).join("big.csv").exists());
        let small = stream::iter([Ok::<_, io::Error>(Bytes::from_static(b"a,b\n1,2\n"))]);
        assert_eq!(shelf.receive(upload, &path, small, 15).await?, 8);
        let again = stream::iter([Ok::<_, io::Error>(Bytes::from_static(b"x"))]);
        assert!(matches!(
            shelf.receive(upload, &path, again, 15).await,
            Err(Received::Duplicate(_))
        ));
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[tokio::test]
    async fn a_version_streams_as_one_archive_of_its_files() -> Result<(), Box<dyn Error>> {
        let root = std::env::temp_dir().join(format!("datasets-{}", Uuid::now_v7()));
        let shelf = Shelf::new(&root);
        let folder = root.join("set/v1/images");
        std::fs::create_dir_all(&folder)?;
        std::fs::write(root.join("set/v1/train.csv"), b"a,b\n1,2\n")?;
        std::fs::write(folder.join("cat.png"), vec![7_u8; 300_000])?;

        let mut bytes = Vec::new();
        let mut stream = std::pin::pin!(shelf.archive("set/v1"));
        while let Some(chunk) = stream.next().await {
            bytes.extend_from_slice(&chunk?);
        }
        let mut archive = tar::Archive::new(bytes.as_slice());
        let mut files: Vec<(String, u64)> = Vec::new();
        for entry in archive.entries()? {
            let entry = entry?;
            if entry.header().entry_type().is_file() {
                files.push((entry.path()?.display().to_string(), entry.size()));
            }
        }
        files.sort();

        assert_eq!(
            files,
            vec![
                ("images/cat.png".to_owned(), 300_000),
                ("train.csv".to_owned(), 8),
            ]
        );
        let missing: Vec<_> = shelf.archive("set/v9").collect().await;
        assert!(matches!(missing.as_slice(), [Err(_)]));
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
