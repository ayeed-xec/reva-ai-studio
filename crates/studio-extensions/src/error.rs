use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_db::DbError;
use studio_plugin::Problem;

use crate::keys::KeyError;

pub const UNAVAILABLE_MESSAGE: &str =
    "This extension is not responding. Try again in a few minutes, or tell your administrator.";

#[derive(Debug, thiserror::Error)]
pub enum ExtensionError {
    #[error("no add-on installation has that id")]
    InstallationNotFound,
    #[error("the add-on description is invalid: {}", .0.join(" "))]
    InvalidManifest(Vec<String>),
    #[error("the add-on description could not be fetched: {0}")]
    ManifestUnreachable(String),
    #[error("an add-on with the id {0} is already installed")]
    AlreadyInstalled(String),
    #[error("the installation is already approved")]
    AlreadyApproved,
    #[error("the installation is still waiting for approval")]
    NotApproved,
    #[error("the add-on did not ask for {0}")]
    PermissionNotRequested(String),
    #[error("the database failed: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the stored add-on description is unreadable: {0}")]
    StoredManifest(#[from] serde_json::Error),
    #[error("the audit log could not be written: {0}")]
    Audit(#[from] DbError),
    #[error(transparent)]
    Keys(#[from] KeyError),
}

impl ExtensionError {
    fn problem(&self) -> Problem {
        match self {
            Self::InstallationNotFound => Problem::new(
                StatusCode::NOT_FOUND,
                "installation_not_found",
                "That add-on is not installed any more. Reload the page to see the current list.",
            ),
            Self::InvalidManifest(problems) => Problem::new(
                StatusCode::BAD_REQUEST,
                "invalid_manifest",
                format!(
                    "This add-on cannot be installed. {} Ask its developer to fix this.",
                    problems.join(" ")
                ),
            ),
            Self::ManifestUnreachable(_) => Problem::new(
                StatusCode::BAD_GATEWAY,
                "manifest_unreachable",
                "The add-on did not answer at that address. Check the address and that the add-on is running, then try again.",
            ),
            Self::AlreadyInstalled(id) => Problem::new(
                StatusCode::CONFLICT,
                "already_installed",
                format!(
                    "An add-on called {id} is already installed. Remove it first to install it again."
                ),
            ),
            Self::AlreadyApproved => Problem::new(
                StatusCode::CONFLICT,
                "already_approved",
                "This add-on is already approved. Reload the page to see it.",
            ),
            Self::NotApproved => Problem::new(
                StatusCode::CONFLICT,
                "not_approved",
                "Approve this add-on before turning it on or off.",
            ),
            Self::PermissionNotRequested(name) => Problem::new(
                StatusCode::BAD_REQUEST,
                "permission_not_requested",
                format!("The add-on did not ask for {name}, so it cannot be approved for it."),
            ),
            Self::Audit(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "audit_unavailable",
                "Nothing was sent because the audit log could not be written. Try again in a minute; if it keeps failing, tell the platform administrator.",
            ),
            Self::Database(_) | Self::StoredManifest(_) | Self::Keys(_) => Problem::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "extensions_failed",
                "The add-on could not be handled because of a problem on the server. The server log has the cause.",
            ),
        }
    }
}

impl IntoResponse for ExtensionError {
    fn into_response(self) -> Response {
        if matches!(
            self,
            Self::Database(_) | Self::StoredManifest(_) | Self::Keys(_) | Self::Audit(_)
        ) {
            tracing::error!(error = %self, "an extension request failed inside the host");
        }
        self.problem().into_response()
    }
}

pub fn problem(status: StatusCode, code: &'static str, message: impl Into<String>) -> Response {
    Problem::new(status, code, message).into_response()
}
