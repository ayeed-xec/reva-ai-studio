use std::sync::Arc;

use studio_plugin::{Clock, UserId};
use studio_ports::notebooks::{HubUserName, ServerState};
use uuid::Uuid;

use crate::error::NotebookError;
use crate::hub::{Hub, hub_name};
use crate::paths::plain_relative_path;
use crate::shelf::LabNotebook;
use crate::{Shared, lab_folder, working};

pub struct LabFolders {
    shared: Arc<Shared>,
    clock: Arc<dyn Clock>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabWork {
    pub title: String,
    pub file_name: String,
    pub on_server: bool,
    pub text: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum LabFolderError {
    #[error("This lab is not open to you, or it does not exist. Open it from your lab list.")]
    LabNotFound,
    #[error("This lab has no notebook file. Tell your faculty.")]
    NoNotebookFile,
    #[error("This lab runs in your browser, so its files are kept there.")]
    InBrowser,
    #[error("Start your notebook first, then try again.")]
    NotRunning,
    #[error("{0} is not a file name the notebook can keep.")]
    BadPath(String),
    #[error("the notebook could not be read or written: {0}")]
    Unavailable(String),
}

impl From<NotebookError> for LabFolderError {
    fn from(error: NotebookError) -> Self {
        match error {
            NotebookError::LabNotFound => Self::LabNotFound,
            NotebookError::NoNotebookFile => Self::NoNotebookFile,
            NotebookError::NotRunning => Self::NotRunning,
            other => Self::Unavailable(other.to_string()),
        }
    }
}

fn inside(folder: &str, path: &str) -> String {
    if folder.is_empty() {
        path.to_owned()
    } else {
        format!("{folder}/{path}")
    }
}

impl LabFolders {
    pub(crate) fn new(shared: Arc<Shared>, clock: Arc<dyn Clock>) -> Self {
        Self { shared, clock }
    }

    async fn lab(&self, person: Uuid, lab: Uuid) -> Result<LabNotebook, LabFolderError> {
        Ok(self
            .shared
            .notebook_of(person, lab, self.clock.now())
            .await?)
    }

    async fn running(
        &self,
        notebook: &LabNotebook,
        person: Uuid,
    ) -> Result<Option<(&Hub, HubUserName)>, LabFolderError> {
        let Some(hub) = self.shared.server_for(notebook) else {
            return Ok(None);
        };
        let user = hub_name(UserId::from_uuid(person)).map_err(NotebookError::from)?;
        if hub.state(&user).await.map_err(NotebookError::from)? == ServerState::Running {
            Ok(Some((hub, user)))
        } else {
            Err(LabFolderError::NotRunning)
        }
    }

    pub async fn notebook(&self, person: Uuid, lab: Uuid) -> Result<LabWork, LabFolderError> {
        let notebook = self.lab(person, lab).await?;
        let file_name = self.shared.notebook_file(&notebook).await?;
        let on_server = self.shared.server_for(&notebook).is_some();
        let text = match self.running(&notebook, person).await {
            Ok(Some((hub, user))) => {
                working::read(hub, &user, &inside(lab_folder(&notebook), &file_name)).await?
            }
            Ok(None) | Err(LabFolderError::NotRunning) => None,
            Err(error) => return Err(error),
        };
        Ok(LabWork {
            title: notebook.title,
            file_name,
            on_server,
            text,
        })
    }

    pub async fn put_file(
        &self,
        person: Uuid,
        lab: Uuid,
        path: &str,
        bytes: &[u8],
    ) -> Result<(), LabFolderError> {
        if path.starts_with('/') || path.ends_with('/') || !plain_relative_path(path) {
            return Err(LabFolderError::BadPath(path.to_owned()));
        }
        let notebook = self.lab(person, lab).await?;
        let (hub, user) = self
            .running(&notebook, person)
            .await?
            .ok_or(LabFolderError::InBrowser)?;
        let folder = lab_folder(&notebook);
        let mut parent = folder.to_owned();
        if let Some((folders, _)) = path.rsplit_once('/') {
            for part in folders.split('/') {
                parent = inside(&parent, part);
                working::make_folder(hub, &user, &parent).await?;
            }
        }
        working::write_bytes(hub, &user, &inside(folder, path), bytes).await?;
        Ok(())
    }
}
