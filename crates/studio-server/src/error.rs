use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_db::DbError;
use studio_observability::MetricsError;
use studio_plugin::{Permission, Problem};

#[derive(Debug, thiserror::Error)]
pub(crate) enum ServerError {
    #[error("the request has no signed-in caller")]
    SignInRequired,
    #[error("the caller lacks permission {0}")]
    Forbidden(Permission),
    #[error("the audit log could not be written: {0}")]
    AuditUnavailable(DbError),
    #[error("metrics could not be rendered: {0}")]
    MetricsUnavailable(MetricsError),
    #[error("no route matches the path")]
    NotFound,
    #[error("a change was sent from another site")]
    CrossSite,
}

impl ServerError {
    pub(crate) fn problem(&self) -> Problem {
        match self {
            Self::SignInRequired => Problem::sign_in_required(),
            Self::Forbidden(permission) => Problem::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                format!(
                    "Your account does not have the {permission} permission. Ask the platform administrator if you need it."
                ),
            ),
            Self::AuditUnavailable(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "audit_unavailable",
                "Nothing was changed because the audit log could not be written. Try again in a minute; if it keeps failing, tell the platform administrator.",
            ),
            Self::MetricsUnavailable(_) => Problem::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "metrics_unavailable",
                "The server could not render its metrics. The server log has the cause.",
            ),
            Self::NotFound => Problem::new(
                StatusCode::NOT_FOUND,
                "not_found",
                "There is nothing at this address. Check the link, or go back to the start page.",
            ),
            Self::CrossSite => Problem::new(
                StatusCode::FORBIDDEN,
                "cross_site_request",
                "Nothing was changed because the request came from another website. Open REVA AI Studio directly and try again.",
            ),
        }
    }
}

impl IntoResponse for ServerError {
    fn into_response(self) -> Response {
        if matches!(
            self,
            Self::AuditUnavailable(_) | Self::MetricsUnavailable(_)
        ) {
            tracing::error!(error = %self, "request failed inside the host");
        }
        self.problem().into_response()
    }
}
