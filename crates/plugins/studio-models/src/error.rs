use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_auth::error::AuthError;
use studio_auth::sealed::SecretStoreError;
use studio_compute::provider::ComputeError;
use studio_plugin::{JobQueueError, Problem};
use studio_ports::inference::InferenceError;

use crate::booking::BookingsError;
use crate::files::hub::HubError;

const UNAVAILABLE: &str = "Your models could not be read or saved just now. Try again in a minute.";

#[derive(Debug, thiserror::Error)]
pub(crate) enum ModelsError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    NotAllowed(String),
    #[error("There is no model with that id that you can see.")]
    NotFound,
    #[error("{0}")]
    TooLarge(String),
    #[error("The upload already holds {held} bytes of this file. Send the part that starts there.")]
    WrongOffset { held: u64 },
    #[error(transparent)]
    Hub(#[from] HubError),
    #[error("the model records could not be read or written: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the model files could not be read or written: {0}")]
    Files(#[from] std::io::Error),
    #[error("the Hugging Face token could not be read or saved: {0}")]
    Secrets(#[from] SecretStoreError),
    #[error("the download could not be queued: {0}")]
    Jobs(#[from] JobQueueError),
    #[error("a key could not be made: {0}")]
    Random(#[from] getrandom::Error),
    #[error("the cluster could not run this: {0}")]
    Compute(#[from] ComputeError),
    #[error(transparent)]
    Bookings(#[from] BookingsError),
    #[error("the shared models could not be listed: {0}")]
    Inference(#[from] InferenceError),
    #[error("the people list could not be read: {0}")]
    People(#[from] AuthError),
    #[error("the cluster did not answer in time")]
    TimedOut,
}

impl ModelsError {
    pub(crate) fn problem(&self) -> Problem {
        match self {
            Self::Invalid(message) => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_model",
                message.clone(),
            ),
            Self::Refused(message) => {
                Problem::new(StatusCode::CONFLICT, "model_refused", message.clone())
            }
            Self::NotAllowed(message) => {
                Problem::new(StatusCode::FORBIDDEN, "not_allowed", message.clone())
            }
            Self::NotFound => {
                Problem::new(StatusCode::NOT_FOUND, "model_not_found", self.to_string())
            }
            Self::TooLarge(message) => Problem::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "over_storage_limit",
                message.clone(),
            ),
            Self::WrongOffset { .. } => {
                Problem::new(StatusCode::CONFLICT, "wrong_offset", self.to_string())
            }
            Self::Hub(HubError::NotFound(_) | HubError::Refused) => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "hugging_face_refused",
                self.to_string(),
            ),
            Self::Hub(HubError::Unavailable(_)) => Problem::new(
                StatusCode::BAD_GATEWAY,
                "hugging_face_unavailable",
                self.to_string(),
            ),
            Self::Compute(ComputeError::AlreadyExists { .. }) => Problem::new(
                StatusCode::CONFLICT,
                "model_refused",
                "Something is already running for this. Wait a minute and try again.",
            ),
            Self::Database(_)
            | Self::Files(_)
            | Self::Secrets(_)
            | Self::Jobs(_)
            | Self::Random(_)
            | Self::Compute(_)
            | Self::Bookings(_)
            | Self::Inference(_)
            | Self::People(_)
            | Self::TimedOut => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "models_unavailable",
                UNAVAILABLE,
            ),
        }
    }

    pub(crate) fn transient(&self) -> bool {
        matches!(
            self,
            Self::Hub(HubError::Unavailable(_))
                | Self::Database(_)
                | Self::Jobs(_)
                | Self::Secrets(_)
                | Self::TimedOut
        )
    }

    pub(crate) fn for_person(&self) -> String {
        match self.problem().status() {
            StatusCode::SERVICE_UNAVAILABLE => UNAVAILABLE.to_owned(),
            _ => self.to_string(),
        }
    }
}

impl IntoResponse for ModelsError {
    fn into_response(self) -> Response {
        let problem = self.problem();
        if problem.status() == StatusCode::SERVICE_UNAVAILABLE {
            tracing::warn!(error = %self, "a models request failed");
        }
        problem.into_response()
    }
}
