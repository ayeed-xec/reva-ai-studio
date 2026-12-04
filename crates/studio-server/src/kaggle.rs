use async_trait::async_trait;
use studio_datasets::{Intake, IntakeDetails, IntakeError};
use studio_kaggle::{
    DatasetShelf, FolderError, Kept, LabNotebook, NewDataset, NotebookFolders, Opened, Room,
    ShelfError,
};
use studio_notebooks::{LabFolderError, LabFolders};
use uuid::Uuid;

pub struct IntakeShelf(pub Intake);

pub struct LabFolderBridge(pub LabFolders);

fn shelf_error(error: IntakeError) -> ShelfError {
    match error {
        IntakeError::TooLarge(message) => ShelfError::TooLarge(message),
        IntakeError::Refused(message) => ShelfError::Refused(message),
        IntakeError::Unavailable(message) => ShelfError::Unavailable(message),
    }
}

fn folder_error(error: LabFolderError) -> FolderError {
    match error {
        LabFolderError::LabNotFound => FolderError::LabNotFound,
        LabFolderError::InBrowser => FolderError::InBrowser,
        LabFolderError::NotRunning => FolderError::NotRunning,
        LabFolderError::NoNotebookFile | LabFolderError::BadPath(_) => {
            FolderError::Refused(error.to_string())
        }
        LabFolderError::Unavailable(message) => FolderError::Unavailable(message),
    }
}

#[async_trait]
impl DatasetShelf for IntakeShelf {
    async fn room(&self, person: Uuid) -> Result<Room, ShelfError> {
        let room = self.0.room(person).await.map_err(shelf_error)?;
        Ok(Room {
            left_bytes: room.left_bytes,
            max_file_bytes: room.max_file_bytes,
        })
    }

    async fn open(&self, person: Uuid) -> Result<Opened, ShelfError> {
        let opened = self.0.open(person).await.map_err(shelf_error)?;
        Ok(Opened {
            id: opened.id,
            folder: opened.folder,
            room: Room {
                left_bytes: opened.room.left_bytes,
                max_file_bytes: opened.room.max_file_bytes,
            },
        })
    }

    async fn keep(
        &self,
        person: Uuid,
        opened: Uuid,
        dataset: NewDataset,
    ) -> Result<Kept, ShelfError> {
        let kept = self
            .0
            .keep(
                person,
                opened,
                IntakeDetails {
                    name: dataset.name,
                    description: dataset.description,
                    source: dataset.source,
                    licence: dataset.licence,
                    in_notebook: dataset.in_notebook,
                },
            )
            .await
            .map_err(shelf_error)?;
        Ok(Kept {
            id: kept.id,
            slug: kept.slug,
            bytes: kept.bytes,
            files: kept.files,
        })
    }

    async fn discard(&self, opened: Uuid) -> Result<(), ShelfError> {
        self.0.discard(opened).await.map_err(shelf_error)
    }
}

#[async_trait]
impl NotebookFolders for LabFolderBridge {
    async fn notebook(&self, person: Uuid, lab: Uuid) -> Result<LabNotebook, FolderError> {
        let work = self.0.notebook(person, lab).await.map_err(folder_error)?;
        Ok(LabNotebook {
            title: work.title,
            file_name: work.file_name,
            on_server: work.on_server,
            text: work.text,
        })
    }

    async fn put_file(
        &self,
        person: Uuid,
        lab: Uuid,
        path: &str,
        bytes: &[u8],
    ) -> Result<(), FolderError> {
        self.0
            .put_file(person, lab, path, bytes)
            .await
            .map_err(folder_error)
    }
}
