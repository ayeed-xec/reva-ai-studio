use axum::http::StatusCode;
use studio_plugin::Problem;
use studio_ports::blobs::BlobError;
use studio_ports::notebooks::NotebookError as HubError;
use studio_ports::value::InvalidValue;

use crate::shelf::ShelfError;

const COULD_NOT_START: &str =
    "Your notebook could not start. Try again; if it keeps failing, tell your faculty.";
const COULD_NOT_OPEN: &str = "Your notebook could not be opened. Try again in a minute; if it keeps failing, tell your faculty.";

#[derive(Debug, thiserror::Error)]
pub enum NotebookError {
    #[error("This lab is not open to you, or it does not exist. Open it from your lab list.")]
    LabNotFound,
    #[error("This notebook has no file with that name. Open the notebook again from the lab page.")]
    FileNotFound,
    #[error(
        "That notebook address belongs to someone else. Open your own notebook from the lab page."
    )]
    NotYours,
    #[error(
        "Notebooks here run in your browser, so there is no notebook server to open. Open your notebook from the lab page."
    )]
    NoServer,
    #[error(
        "Notebook servers open on their own address, not this one. Open your notebook from the lab page."
    )]
    NotHere,
    #[error(transparent)]
    Shelf(#[from] ShelfError),
    #[error("the notebook service failed: {0}")]
    Hub(#[from] HubError),
    #[error("lab files could not be read: {0}")]
    Files(#[from] BlobError),
    #[error("a notebook name could not be formed: {0}")]
    Name(#[from] InvalidValue),
    #[error("the notebook server could not be reached: {0}")]
    Upstream(String),
    #[error("the browser notebook files could not be read: {0}")]
    Assets(#[from] std::io::Error),
}

impl From<NotebookError> for Problem {
    fn from(error: NotebookError) -> Self {
        let (status, code) = match &error {
            NotebookError::LabNotFound => (StatusCode::NOT_FOUND, "lab_not_found"),
            NotebookError::FileNotFound => (StatusCode::NOT_FOUND, "file_not_found"),
            NotebookError::NotYours => (StatusCode::FORBIDDEN, "not_your_notebook"),
            NotebookError::NoServer => (StatusCode::CONFLICT, "no_notebook_server"),
            NotebookError::NotHere => (StatusCode::NOT_FOUND, "not_a_notebook_address"),
            NotebookError::Hub(HubError::StartFailed(_)) => {
                (StatusCode::BAD_GATEWAY, "notebook_did_not_start")
            }
            _ => (StatusCode::SERVICE_UNAVAILABLE, "notebook_unavailable"),
        };
        if status.is_client_error() {
            return Problem::new(status, code, error.to_string());
        }
        tracing::error!(%error, "a notebook request failed");
        let message = if status == StatusCode::BAD_GATEWAY {
            COULD_NOT_START
        } else {
            COULD_NOT_OPEN
        };
        Problem::new(status, code, message)
    }
}
