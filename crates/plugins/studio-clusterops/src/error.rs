use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_auth::error::AuthError;
use studio_cluster::kubernetes::ClusterError;
use studio_plugin::Problem;

use crate::actions::Refusal;
use crate::runbooks::RunbookRefusal;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ConsoleFailure {
    #[error("{0}")]
    Cluster(#[from] ClusterError),
    #[error("a cluster console table could not be read or written: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the names of the people involved could not be read: {0}")]
    People(#[from] AuthError),
    #[error("{0}")]
    Missing(String),
    #[error(
        "REVA AI Studio does not look after the space `{0}`. Pick a program from the Fix a problem list."
    )]
    NotWatched(String),
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error(transparent)]
    Runbook(#[from] RunbookRefusal),
    #[error("the studio's upload folder could not be used: {0}")]
    Disk(#[from] std::io::Error),
}

impl ConsoleFailure {
    fn problem(&self) -> Problem {
        let text = self.to_string();
        let (status, code) = match self {
            Self::Cluster(ClusterError::Invalid(_)) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "invalid_name")
            }
            Self::Cluster(ClusterError::Changed { .. }) => {
                (StatusCode::CONFLICT, "cluster_changed")
            }
            Self::Cluster(ClusterError::Unavailable { .. }) => {
                (StatusCode::SERVICE_UNAVAILABLE, "cluster_unavailable")
            }
            Self::Cluster(ClusterError::Forbidden(_)) => {
                (StatusCode::BAD_GATEWAY, "cluster_permission")
            }
            Self::Cluster(_) => (StatusCode::BAD_GATEWAY, "cluster_refused"),
            Self::Disk(_) => {
                return Problem::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "upload_store_unavailable",
                    "The studio could not read or write its model upload folder. Check that upload_dir under [clusterops.serving] exists, has room and belongs to the studio's user.",
                );
            }
            Self::Database(_) | Self::People(_) => {
                return Problem::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "console_store_unavailable",
                    "The cluster console records could not be read or saved. Try again in a minute; if it keeps failing, check the server log.",
                );
            }
            Self::Missing(_) | Self::NotWatched(_) => (StatusCode::NOT_FOUND, "not_found"),
            Self::Refused(refusal) => refusal.status(),
            Self::Runbook(refusal) => refusal.status(),
        };
        Problem::new(status, code, text)
    }

    fn is_fault(&self) -> bool {
        matches!(
            self,
            Self::Database(_)
                | Self::People(_)
                | Self::Disk(_)
                | Self::Cluster(
                    ClusterError::Unavailable { .. }
                        | ClusterError::Unauthenticated
                        | ClusterError::Forbidden(_)
                )
        )
    }
}

impl IntoResponse for ConsoleFailure {
    fn into_response(self) -> Response {
        if self.is_fault() {
            tracing::error!(error = %self, "a cluster console request failed");
        }
        self.problem().into_response()
    }
}
