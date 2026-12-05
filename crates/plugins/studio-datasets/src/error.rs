use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_auth::error::AuthError;
use studio_auth::roles::RoleError;
use studio_auth::sealed::SecretStoreError;
use studio_plugin::{JobQueueError, Problem};
use studio_ports::datasets::DatasetError;
use studio_ports::roster::RosterError;

const UNAVAILABLE: &str =
    "The datasets could not be read or saved just now. Try again in a minute.";

#[derive(Debug, thiserror::Error)]
pub(crate) enum DatasetsError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    NotAllowed(String),
    #[error("There is no dataset with that id that you can see.")]
    NotFound,
    #[error("{0}")]
    TooLarge(String),
    #[error("{0}")]
    OneDriveOff(String),
    #[error("{0}")]
    OneDrive(String),
    #[error("the dataset records could not be read or written: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the dataset files could not be read or written: {0}")]
    Files(#[from] std::io::Error),
    #[error(transparent)]
    Roster(#[from] RosterError),
    #[error("the people list could not be read: {0}")]
    People(#[from] AuthError),
    #[error("the roles could not be read: {0}")]
    Roles(#[from] RoleError),
    #[error("the OneDrive connection could not be read or saved: {0}")]
    Secrets(#[from] SecretStoreError),
    #[error("the OneDrive import could not be queued: {0}")]
    Jobs(#[from] JobQueueError),
    #[error("a OneDrive sign-in key could not be made: {0}")]
    Random(#[from] getrandom::Error),
    #[error("the copy to the GPU cluster could not be queued: {0}")]
    Enqueue(#[from] studio_db::DbError),
}

impl DatasetsError {
    pub(crate) fn problem(&self) -> Problem {
        match self {
            Self::Invalid(message) => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_dataset",
                message.clone(),
            ),
            Self::Refused(message) => {
                Problem::new(StatusCode::CONFLICT, "dataset_refused", message.clone())
            }
            Self::NotAllowed(message) => {
                Problem::new(StatusCode::FORBIDDEN, "not_allowed", message.clone())
            }
            Self::NotFound => {
                Problem::new(StatusCode::NOT_FOUND, "dataset_not_found", self.to_string())
            }
            Self::TooLarge(message) => Problem::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "over_storage_limit",
                message.clone(),
            ),
            Self::OneDriveOff(message) => Problem::new(
                StatusCode::CONFLICT,
                "onedrive_not_connected",
                message.clone(),
            ),
            Self::OneDrive(message) => {
                Problem::new(StatusCode::BAD_GATEWAY, "onedrive_failed", message.clone())
            }
            Self::Database(_)
            | Self::Files(_)
            | Self::Roster(_)
            | Self::People(_)
            | Self::Roles(_)
            | Self::Secrets(_)
            | Self::Jobs(_)
            | Self::Random(_)
            | Self::Enqueue(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "datasets_unavailable",
                UNAVAILABLE,
            ),
        }
    }

    pub(crate) fn for_person(&self) -> String {
        match self.problem().status() {
            StatusCode::SERVICE_UNAVAILABLE => UNAVAILABLE.to_owned(),
            _ => self.to_string(),
        }
    }
}

impl From<DatasetsError> for DatasetError {
    fn from(error: DatasetsError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl IntoResponse for DatasetsError {
    fn into_response(self) -> Response {
        let problem = self.problem();
        if problem.status() == StatusCode::SERVICE_UNAVAILABLE {
            tracing::warn!(error = %self, "a dataset request failed");
        }
        problem.into_response()
    }
}
