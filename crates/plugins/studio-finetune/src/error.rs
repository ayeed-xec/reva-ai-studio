use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_compute::provider::ComputeError;
use studio_plugin::Problem;
use studio_ports::datasets::DatasetError;
use studio_ports::roster::RosterError;
use studio_ports::value::InvalidValue;

use crate::booking::BookingsError;
use crate::domain::Refusal;
use crate::service::OUTBOUND_TIMEOUT;

#[derive(Debug, thiserror::Error)]
pub(crate) enum FinetuneError {
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("no run with that id belongs to the caller")]
    NotFound,
    #[error("the run has already finished")]
    AlreadyFinished,
    #[error(transparent)]
    Bookings(#[from] BookingsError),
    #[error(transparent)]
    Compute(#[from] ComputeError),
    #[error("an outbound call did not answer within {} seconds", OUTBOUND_TIMEOUT.as_secs())]
    Timeout,
    #[error("the fine-tune records could not be read or written: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the training job could not be described: {0}")]
    Spec(InvalidValue),
    #[error("class fine-tuning is not set up on this server")]
    ClassOff,
    #[error("the caller does not teach that batch")]
    NotYourBatch,
    #[error("class fine-tuning is not open to the caller's batches")]
    BatchNotAllowed,
    #[error("no lab window with that id")]
    WindowNotFound,
    #[error("the lab window has already ended")]
    WindowEnded,
    #[error(transparent)]
    Roster(#[from] RosterError),
    #[error("the next class queue pass could not be scheduled: {0}")]
    Jobs(#[from] studio_db::DbError),
    #[error("the class queue pass could not be encoded: {0}")]
    Encode(serde_json::Error),
    #[error(transparent)]
    Library(#[from] DatasetError),
    #[error("aiDAPTIV fine-tuning is not set up on this server")]
    AidaptivOff,
}

impl FinetuneError {
    pub(crate) fn is_upstream(&self) -> bool {
        matches!(
            self,
            Self::Bookings(_) | Self::Compute(_) | Self::Roster(_) | Self::Timeout
        )
    }

    fn problem(&self) -> Problem {
        match self {
            Self::Invalid(message) => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_run",
                message.clone(),
            ),
            Self::Refused(refusal) => refused(refusal),
            Self::NotFound => Problem::new(
                StatusCode::NOT_FOUND,
                "run_not_found",
                "None of your fine-tune runs has that id. Open the run from your list of runs.",
            ),
            Self::AlreadyFinished => Problem::new(
                StatusCode::CONFLICT,
                "run_finished",
                "This run has already finished, so there is nothing to stop.",
            ),
            Self::Bookings(error) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "bookings_unavailable",
                format!("Nothing was changed because {error}. Try again in a minute."),
            ),
            Self::Compute(error) => cluster(error),
            Self::Timeout => Problem::new(
                StatusCode::GATEWAY_TIMEOUT,
                "cluster_timeout",
                format!(
                    "The cluster or the booking records did not answer within {} seconds. Try again in a minute.",
                    OUTBOUND_TIMEOUT.as_secs()
                ),
            ),
            Self::Database(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "runs_unavailable",
                "The fine-tune records could not be read from the database. Try again in a minute; if it keeps failing, check the server log.",
            ),
            Self::Spec(_) => Problem::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "job_spec_invalid",
                "The training job could not be described for the cluster. The server log names the value that was refused.",
            ),
            Self::ClassOff => Problem::new(
                StatusCode::CONFLICT,
                "class_fine_tune_off",
                "Class fine-tuning is not set up on this server yet. Ask the lab administrator to turn it on.",
            ),
            Self::NotYourBatch => Problem::new(
                StatusCode::FORBIDDEN,
                "not_batch_teacher",
                "You can open lab windows only for the batches you teach.",
            ),
            Self::BatchNotAllowed => Problem::new(
                StatusCode::FORBIDDEN,
                "batch_not_allowed",
                "Class fine-tuning is open to some batches only, and yours is not one of them yet. Ask your faculty member if your batch should have it.",
            ),
            Self::WindowNotFound => Problem::new(
                StatusCode::NOT_FOUND,
                "lab_window_not_found",
                "No lab window has that id. Open the window from the list on the Fine-tune page.",
            ),
            Self::WindowEnded => Problem::new(
                StatusCode::CONFLICT,
                "lab_window_ended",
                "This lab window has already ended, so there is nothing to close.",
            ),
            Self::Roster(error) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "class_lists_unavailable",
                format!("Nothing was changed because {error}."),
            ),
            Self::Jobs(_) | Self::Encode(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "queue_unavailable",
                "The class queue could not be advanced. Your run is saved; it will start on the next pass. If it keeps failing, check the server log.",
            ),
            Self::Library(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "datasets_unavailable",
                "Your Datasets library could not be read just now. Try again in a minute, or upload the file here instead.",
            ),
            Self::AidaptivOff => Problem::new(
                StatusCode::CONFLICT,
                "aidaptiv_off",
                "aiDAPTIV fine-tuning is not set up on this server yet. Use the Standard engine, or ask the AI Lab administrators to turn it on.",
            ),
        }
    }
}

fn refused(refusal: &Refusal) -> Problem {
    let (status, code) = match refusal {
        Refusal::NotYourBooking
        | Refusal::BookingNotStarted { .. }
        | Refusal::BookingEnded { .. } => (StatusCode::CONFLICT, "outside_booking"),
        Refusal::BookingBusy { .. } => (StatusCode::CONFLICT, "booking_busy"),
        Refusal::TooBigForClassGpu { .. } => (StatusCode::FORBIDDEN, "class_limit"),
        Refusal::ClassRunActive { .. } => (StatusCode::CONFLICT, "class_run_active"),
        Refusal::NoMinutesLeft { .. } => (StatusCode::CONFLICT, "no_minutes_left"),
        Refusal::ResearchInBooking => (StatusCode::CONFLICT, "research_needs_booking"),
        Refusal::AidaptivForResearchers => (StatusCode::FORBIDDEN, "aidaptiv_researchers_only"),
        Refusal::OffloadFull { .. } => (StatusCode::CONFLICT, "aidaptiv_full"),
        Refusal::NotYourRun => (StatusCode::NOT_FOUND, "continue_run_not_found"),
        Refusal::RunNotFinished { .. } | Refusal::OtherTemplate { .. } => {
            (StatusCode::CONFLICT, "cannot_continue_run")
        }
    };
    Problem::new(status, code, refusal.to_string())
}

fn cluster(error: &ComputeError) -> Problem {
    let (status, code) = match error {
        ComputeError::Unavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, "cluster_unavailable"),
        _ => (StatusCode::BAD_GATEWAY, "cluster_refused"),
    };
    Problem::new(
        status,
        code,
        format!("The cluster did not carry out the request: {error}"),
    )
}

impl IntoResponse for FinetuneError {
    fn into_response(self) -> Response {
        if matches!(
            self,
            Self::Database(_) | Self::Spec(_) | Self::Compute(_) | Self::Jobs(_) | Self::Encode(_)
        ) {
            tracing::error!(error = %self, "a fine-tune request failed");
        }
        self.problem().into_response()
    }
}
