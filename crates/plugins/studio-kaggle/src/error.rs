use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_auth::sealed::SecretStoreError;
use studio_plugin::{JobQueueError, Problem};
use studio_ports::blobs::BlobError;

use crate::api::Failure;
use crate::ports::{FolderError, ShelfError};
use crate::unzip::UnzipError;

const UNAVAILABLE: &str =
    "Kaggle details could not be read or saved just now. Try again in a minute.";
const UNREACHABLE: &str = "Kaggle could not be reached just now. Try again in a few minutes; if it keeps failing, tell the studio admin that www.kaggle.com may be blocked.";
const REFUSED_KEY: &str = "Kaggle did not accept your username and API key. Make a new API token on kaggle.com (Settings, API, Create New Token) and connect again.";
const BUSY: &str = "Kaggle is busy and asked the studio to wait. Try again in a few minutes.";
const MISSING: &str = "Kaggle has nothing at that address. Check the name and try again.";

#[derive(Debug, thiserror::Error)]
pub(crate) enum KaggleError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    NotAllowed(String),
    #[error("{0}")]
    NotConnected(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    TooLarge(String),
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Kaggle(String),
    #[error("{0}")]
    Unreachable(String),
    #[error("the Kaggle records could not be read or written: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the Kaggle key could not be read or saved: {0}")]
    Secrets(#[from] SecretStoreError),
    #[error("a Kaggle job could not be queued: {0}")]
    Jobs(#[from] JobQueueError),
    #[error("Kaggle output files could not be kept: {0}")]
    Files(#[from] BlobError),
    #[error("a file could not be read or written: {0}")]
    Io(#[from] std::io::Error),
    #[error("the dataset library could not be used: {0}")]
    Library(String),
    #[error("the notebook could not be used: {0}")]
    Notebook(String),
}

impl From<Failure> for KaggleError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Unauthorised => Self::NotConnected(REFUSED_KEY.to_owned()),
            Failure::Forbidden(reason) => Self::Refused(format!(
                "Kaggle refused this: {reason}. If the dataset asks you to accept its rules or licence, open it on kaggle.com, accept, then try again."
            )),
            Failure::Missing => Self::NotFound(MISSING.to_owned()),
            Failure::Busy => Self::Kaggle(BUSY.to_owned()),
            Failure::Unreachable(reason) => {
                tracing::warn!(%reason, "Kaggle could not be reached");
                Self::Unreachable(UNREACHABLE.to_owned())
            }
            Failure::Upstream(reason) => {
                tracing::warn!(%reason, "Kaggle did not answer as expected");
                Self::Kaggle(
                    "Kaggle did not answer as expected. Try again in a few minutes.".to_owned(),
                )
            }
        }
    }
}

impl From<ShelfError> for KaggleError {
    fn from(error: ShelfError) -> Self {
        match error {
            ShelfError::NotSetUp => Self::Refused(error.to_string()),
            ShelfError::TooLarge(message) => Self::TooLarge(message),
            ShelfError::Refused(message) => Self::Refused(message),
            ShelfError::Unavailable(reason) => Self::Library(reason),
        }
    }
}

impl From<FolderError> for KaggleError {
    fn from(error: FolderError) -> Self {
        match error {
            FolderError::LabNotFound => Self::NotFound(error.to_string()),
            FolderError::NotSetUp | FolderError::InBrowser | FolderError::NotRunning => {
                Self::Refused(error.to_string())
            }
            FolderError::Refused(message) => Self::Refused(message),
            FolderError::Unavailable(reason) => Self::Notebook(reason),
        }
    }
}

impl From<UnzipError> for KaggleError {
    fn from(error: UnzipError) -> Self {
        match error {
            UnzipError::TooLarge | UnzipError::FileTooLarge(_) => Self::TooLarge(error.to_string()),
            UnzipError::Io(error) => Self::Io(error),
            other => Self::Refused(other.to_string()),
        }
    }
}

impl KaggleError {
    pub(crate) fn problem(&self) -> Problem {
        let (status, code) = match self {
            Self::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_kaggle_request"),
            Self::NotAllowed(_) => (StatusCode::FORBIDDEN, "not_allowed"),
            Self::NotConnected(_) => (StatusCode::CONFLICT, "kaggle_not_connected"),
            Self::NotFound(_) => (StatusCode::NOT_FOUND, "kaggle_not_found"),
            Self::TooLarge(_) => (StatusCode::PAYLOAD_TOO_LARGE, "over_storage_limit"),
            Self::Refused(_) => (StatusCode::CONFLICT, "kaggle_refused"),
            Self::Kaggle(_) => (StatusCode::BAD_GATEWAY, "kaggle_failed"),
            Self::Unreachable(_) => (StatusCode::BAD_GATEWAY, "kaggle_unreachable"),
            _ => {
                return Problem::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "kaggle_unavailable",
                    UNAVAILABLE,
                );
            }
        };
        Problem::new(status, code, self.to_string())
    }

    pub(crate) fn for_person(&self) -> String {
        match self.problem().status() {
            StatusCode::SERVICE_UNAVAILABLE => UNAVAILABLE.to_owned(),
            _ => self.to_string(),
        }
    }
}

impl IntoResponse for KaggleError {
    fn into_response(self) -> Response {
        let problem = self.problem();
        if problem.status() == StatusCode::SERVICE_UNAVAILABLE {
            tracing::warn!(error = %self, "a Kaggle request failed");
        }
        problem.into_response()
    }
}
