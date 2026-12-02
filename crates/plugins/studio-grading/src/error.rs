use axum::http::StatusCode;
use studio_auth::error::AuthError;
use studio_db::DbError;
use studio_plugin::Problem;
use studio_ports::blobs::BlobError;
use studio_ports::grading::GradingError;
use studio_ports::value::InvalidValue;

use crate::domain::Invalid;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the assignment has no grading set up")]
    NoSuchAssignment,
    #[error("the submission does not exist")]
    NoSuchSubmission,
    #[error("the submission has not been graded yet")]
    NotGraded,
    #[error("the submission has no executed notebook")]
    NoExecutedNotebook,
    #[error(transparent)]
    Invalid(#[from] Invalid),
    #[error("the database could not be used: {0}")]
    Database(#[from] DbError),
    #[error("the user directory could not be read: {0}")]
    Directory(#[from] AuthError),
    #[error(transparent)]
    Files(#[from] BlobError),
    #[error("a file key could not be formed: {0}")]
    Key(#[from] InvalidValue),
    #[error(transparent)]
    Runner(#[from] GradingError),
    #[error("the grading job could not be encoded: {0}")]
    Encode(#[from] serde_json::Error),
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(DbError::Query(error))
    }
}

impl From<Error> for Problem {
    fn from(error: Error) -> Self {
        match error {
            Error::NoSuchAssignment => Problem::new(
                StatusCode::NOT_FOUND,
                "assignment_not_set_up",
                "This assignment has no grading set up. Ask your instructor to add its checks.",
            ),
            Error::NoSuchSubmission => Problem::new(
                StatusCode::NOT_FOUND,
                "submission_not_found",
                "There is no such submission. Go back to the list and choose it again.",
            ),
            Error::NotGraded => Problem::new(
                StatusCode::CONFLICT,
                "not_graded_yet",
                "This submission is still waiting to be graded. Change its score once grading has finished.",
            ),
            Error::NoExecutedNotebook => Problem::new(
                StatusCode::NOT_FOUND,
                "no_executed_notebook",
                "This submission has no executed notebook: grading has not finished, or stopped before the notebook could be saved.",
            ),
            Error::Invalid(invalid) => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid",
                invalid.to_string(),
            ),
            unavailable => {
                tracing::error!(error = %unavailable, "a grading request could not be completed");
                Problem::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "grading_unavailable",
                    "Grading could not reach its database or file store. Nothing was changed; try again in a minute, and tell the AI Lab administrators if it keeps failing.",
                )
            }
        }
    }
}
