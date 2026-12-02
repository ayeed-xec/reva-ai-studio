use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_auth::error::AuthError;
use studio_db::DbError;
use studio_plugin::Problem;
use studio_ports::inference::InferenceError;
use uuid::Uuid;

use crate::audit::AuditQueryError;
use crate::settings::InvalidSetting;
use crate::switch::{RouterTier, SwitchRefused};

#[derive(Debug, thiserror::Error)]
pub(crate) enum AdminError {
    #[error("an admin table could not be read or written: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the audit log could not be read: {0}")]
    AuditLog(#[from] DbError),
    #[error("the list of people could not be read: {0}")]
    People(#[from] AuthError),
    #[error("an audit entry time could not be written for the export: {0}")]
    ExportTime(#[from] time::error::Format),
    #[error("the stored settings are outside their ranges: {0}")]
    StoredSetting(InvalidSetting),
    #[error(transparent)]
    Setting(#[from] InvalidSetting),
    #[error(transparent)]
    Switch(#[from] SwitchRefused),
    #[error(transparent)]
    AuditQuery(#[from] AuditQueryError),
    #[error("model switch {0} does not exist")]
    UnknownSwitch(Uuid),
    #[error("the {tier} router did not list its models: {source}")]
    RouterUnavailable {
        tier: RouterTier,
        source: InferenceError,
    },
}

impl AdminError {
    fn problem(&self) -> Problem {
        match self {
            Self::Database(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "admin_store_unavailable",
                "The admin records could not be read or saved, so nothing was changed. Try again in a minute; if it keeps failing, check the server log.",
            ),
            Self::AuditLog(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "audit_log_unavailable",
                "The audit log could not be read from the database. Try again in a minute; if it keeps failing, check the server log.",
            ),
            Self::People(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "people_unavailable",
                "The names of the people involved could not be read from the database. Try again in a minute; if it keeps failing, check the server log.",
            ),
            Self::ExportTime(_) => Problem::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "export_failed",
                "The audit log export could not be written. The server log has the cause.",
            ),
            Self::StoredSetting(_) => Problem::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "settings_unreadable",
                "The stored settings could not be read back. Save the settings again to replace them; the server log has the cause.",
            ),
            Self::Setting(refused) => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_setting",
                refused.to_string(),
            ),
            Self::Switch(refused) => {
                let (status, code) = match refused {
                    SwitchRefused::AlreadyOpen { .. } => (StatusCode::CONFLICT, "switch_waiting"),
                    SwitchRefused::AlreadyResolved { .. } => {
                        (StatusCode::CONFLICT, "switch_resolved")
                    }
                    _ => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_switch"),
                };
                Problem::new(status, code, refused.to_string())
            }
            Self::AuditQuery(refused) => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_audit_query",
                refused.to_string(),
            ),
            Self::UnknownSwitch(_) => Problem::new(
                StatusCode::NOT_FOUND,
                "unknown_switch",
                "There is no model switch at this address. Reload the model catalogue to see the current requests.",
            ),
            Self::RouterUnavailable { tier, source } => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "router_unavailable",
                format!(
                    "The {tier} router did not answer, so the request could not be checked against the models it serves ({source}). Try again in a minute."
                ),
            ),
        }
    }

    fn is_fault(&self) -> bool {
        matches!(
            self,
            Self::Database(_)
                | Self::AuditLog(_)
                | Self::People(_)
                | Self::ExportTime(_)
                | Self::StoredSetting(_)
                | Self::RouterUnavailable { .. }
        )
    }
}

impl IntoResponse for AdminError {
    fn into_response(self) -> Response {
        if self.is_fault() {
            tracing::error!(error = %self, "an admin request failed");
        }
        self.problem().into_response()
    }
}
