use std::path::PathBuf;

use async_trait::async_trait;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub left_bytes: u64,
    pub max_file_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: Uuid,
    pub folder: PathBuf,
    pub room: Room,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewDataset {
    pub name: String,
    pub description: String,
    pub source: String,
    pub licence: Option<String>,
    pub in_notebook: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub id: Uuid,
    pub slug: String,
    pub bytes: u64,
    pub files: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum ShelfError {
    #[error(
        "The dataset library is not set up on this studio, so Kaggle datasets cannot be imported. Tell the studio admin."
    )]
    NotSetUp,
    #[error("{0}")]
    TooLarge(String),
    #[error("{0}")]
    Refused(String),
    #[error("the dataset library could not be used: {0}")]
    Unavailable(String),
}

#[async_trait]
pub trait DatasetShelf: Send + Sync {
    async fn room(&self, person: Uuid) -> Result<Room, ShelfError>;

    async fn open(&self, person: Uuid) -> Result<Opened, ShelfError>;

    async fn keep(
        &self,
        person: Uuid,
        opened: Uuid,
        dataset: NewDataset,
    ) -> Result<Kept, ShelfError>;

    async fn discard(&self, opened: Uuid) -> Result<(), ShelfError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabNotebook {
    pub title: String,
    pub file_name: String,
    pub on_server: bool,
    pub text: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error("Notebooks are not set up on this studio. Tell the studio admin.")]
    NotSetUp,
    #[error("This lab is not open to you, or it does not exist. Open it from your lab list.")]
    LabNotFound,
    #[error("This lab runs in your browser, so its files are kept there.")]
    InBrowser,
    #[error("Start your notebook first, then try again.")]
    NotRunning,
    #[error("{0}")]
    Refused(String),
    #[error("the notebook could not be read or written: {0}")]
    Unavailable(String),
}

#[async_trait]
pub trait NotebookFolders: Send + Sync {
    async fn notebook(&self, person: Uuid, lab: Uuid) -> Result<LabNotebook, FolderError>;

    async fn put_file(
        &self,
        person: Uuid,
        lab: Uuid,
        path: &str,
        bytes: &[u8],
    ) -> Result<(), FolderError>;
}

pub struct NoLibrary;

#[async_trait]
impl DatasetShelf for NoLibrary {
    async fn room(&self, _person: Uuid) -> Result<Room, ShelfError> {
        Err(ShelfError::NotSetUp)
    }

    async fn open(&self, _person: Uuid) -> Result<Opened, ShelfError> {
        Err(ShelfError::NotSetUp)
    }

    async fn keep(
        &self,
        _person: Uuid,
        _opened: Uuid,
        _dataset: NewDataset,
    ) -> Result<Kept, ShelfError> {
        Err(ShelfError::NotSetUp)
    }

    async fn discard(&self, _opened: Uuid) -> Result<(), ShelfError> {
        Ok(())
    }
}

pub struct NoNotebooks;

#[async_trait]
impl NotebookFolders for NoNotebooks {
    async fn notebook(&self, _person: Uuid, _lab: Uuid) -> Result<LabNotebook, FolderError> {
        Err(FolderError::NotSetUp)
    }

    async fn put_file(
        &self,
        _person: Uuid,
        _lab: Uuid,
        _path: &str,
        _bytes: &[u8],
    ) -> Result<(), FolderError> {
        Err(FolderError::NotSetUp)
    }
}
