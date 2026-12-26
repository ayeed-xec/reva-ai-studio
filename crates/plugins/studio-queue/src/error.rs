use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_auth::error::AuthError;
use studio_compute::provider::ComputeError;
use studio_plugin::Problem;
use studio_ports::value::InvalidValue;

use crate::bookings::BookingsUnavailable;
use crate::domain::Refusal;
use crate::service::OUTBOUND_TIMEOUT;

#[derive(Debug, thiserror::Error)]
pub(crate) enum QueueError {
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("no job or window with that id is open to the caller")]
    NotFound,
    #[error("the job or window is not in a state that allows this")]
    WrongState(&'static str),
    #[error(transparent)]
    Compute(#[from] ComputeError),
    #[error("the cluster did not answer within {} seconds", OUTBOUND_TIMEOUT.as_secs())]
    Timeout,
    #[error("the queue records could not be read or written: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the list of people could not be read: {0}")]
    People(#[from] AuthError),
    #[error("the job could not be described for the cluster: {0}")]
    Spec(InvalidValue),
    #[error(transparent)]
    Bookings(#[from] BookingsUnavailable),
    #[error("the next queue check could not be scheduled: {0}")]
    Jobs(#[from] studio_db::DbError),
    #[error("the next queue check could not be encoded: {0}")]
    Encode(serde_json::Error),
    #[error("the dataset library could not be read: {0}")]
    Library(String),
    #[error("{0}")]
    NotReady(String),
}

impl QueueError {
    pub(crate) fn is_upstream(&self) -> bool {
        matches!(
            self,
            Self::Compute(_) | Self::Timeout | Self::Bookings(_) | Self::Library(_)
        )
    }

    fn problem(&self) -> Problem {
        match self {
            Self::Invalid(message) => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_request",
                message.clone(),
            ),
            Self::Refused(refusal) => Problem::new(
                StatusCode::CONFLICT,
                match refusal {
                    Refusal::NeedsWholeGpuWindow
                    | Refusal::WindowTooSmall { .. }
                    | Refusal::WindowEndsSooner { .. } => "needs_whole_gpu_window",
                    Refusal::FolderBusy { .. } => "checkpoint_folder_busy",
                    Refusal::NeedsGpuTime { .. } => "needs_gpu_time",
                    _ => "window_not_allowed",
                },
                refusal.to_string(),
            ),
            Self::NotFound => Problem::new(
                StatusCode::NOT_FOUND,
                "not_found",
                "Nothing of yours has that id. Open it again from your list.",
            ),
            Self::WrongState(message) => {
                Problem::new(StatusCode::CONFLICT, "wrong_state", *message)
            }
            Self::Compute(error) => Problem::new(
                StatusCode::BAD_GATEWAY,
                "cluster_refused",
                format!("The cluster did not carry out the request: {error}"),
            ),
            Self::Timeout => Problem::new(
                StatusCode::GATEWAY_TIMEOUT,
                "cluster_timeout",
                format!(
                    "The cluster did not answer within {} seconds. Try again in a minute.",
                    OUTBOUND_TIMEOUT.as_secs()
                ),
            ),
            Self::Bookings(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "bookings_unavailable",
                "The GPU bookings could not be read, so free GPU shares could not be counted. Try again in a minute.",
            ),
            Self::Database(_) | Self::People(_) | Self::Jobs(_) | Self::Encode(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "queue_unavailable",
                "Your experiments could not be read from the database. Try again in a minute; if it keeps failing, tell the AI Lab administrators.",
            ),
            Self::Spec(_) => Problem::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "job_spec_invalid",
                "The job could not be described for the cluster. The server log names the value that was refused.",
            ),
            Self::Library(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "datasets_unavailable",
                "The Datasets library could not be read just now. Try again in a minute.",
            ),
            Self::NotReady(message) => {
                Problem::new(StatusCode::CONFLICT, "dataset_not_ready", message.clone())
            }
        }
    }
}

impl IntoResponse for QueueError {
    fn into_response(self) -> Response {
        if matches!(
            self,
            Self::Database(_)
                | Self::People(_)
                | Self::Spec(_)
                | Self::Compute(_)
                | Self::Jobs(_)
                | Self::Encode(_)
        ) {
            tracing::error!(error = %self, "a queue request failed");
        }
        self.problem().into_response()
    }
}
