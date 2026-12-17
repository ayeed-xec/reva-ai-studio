use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_plugin::Problem;

#[derive(Debug, thiserror::Error)]
pub enum PlannerError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    PracticeLimit(String),
    #[error("{0}")]
    Busy(String),
    #[error("{0}")]
    Cluster(#[from] crate::gpus::cluster::ClusterProblem),
    #[error("database: {0}")]
    Database(sqlx::Error),
    #[error("database: {0}")]
    Store(#[from] studio_db::DbError),
}

impl From<sqlx::Error> for PlannerError {
    fn from(error: sqlx::Error) -> Self {
        if let sqlx::Error::Database(database) = &error {
            match database.code().as_deref() {
                Some("23P01") => {
                    return Self::Conflict(format!(
                        "That time is already taken or blocked: {}. Choose another time.",
                        database.message()
                    ));
                }
                Some("23000") => {
                    return Self::Conflict(database.message().to_owned());
                }
                Some("55P03" | "40P01" | "40001") => {
                    return Self::busy();
                }
                _ => {}
            }
        }
        if matches!(error, sqlx::Error::PoolTimedOut) {
            return Self::busy();
        }
        Self::Database(error)
    }
}

impl PlannerError {
    fn busy() -> Self {
        Self::Busy("The calendar is busy, try again in a moment.".to_owned())
    }
}

impl IntoResponse for PlannerError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            Self::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_request"),
            Self::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict(_) => (StatusCode::CONFLICT, "calendar_conflict"),
            Self::Forbidden(_) => (StatusCode::FORBIDDEN, "forbidden"),
            Self::PracticeLimit(_) => (StatusCode::CONFLICT, "practice_limit"),
            Self::Busy(_) => (StatusCode::SERVICE_UNAVAILABLE, "calendar_busy"),
            Self::Cluster(problem) => (StatusCode::BAD_GATEWAY, problem.code()),
            Self::Database(_) | Self::Store(_) => {
                tracing::error!(error = %self, "planner request failed");
                return Problem::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "planner_failed",
                    "The planner could not finish this request. Try again.",
                )
                .into_response();
            }
        };
        Problem::new(status, code, self.to_string()).into_response()
    }
}
