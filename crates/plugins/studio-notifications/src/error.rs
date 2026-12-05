use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_auth::error::AuthError;
use studio_db::DbError;
use studio_plugin::Problem;
use studio_ports::roster::RosterError;
use studio_ports::submissions::SubmissionsError;
use uuid::Uuid;

use crate::domain::Invalid;

#[derive(Debug, thiserror::Error)]
pub(crate) enum NotificationsError {
    #[error(transparent)]
    Invalid(#[from] Invalid),
    #[error("Teams channel {channel} is not set up on this server")]
    UnknownTeamsChannel {
        channel: String,
        available: Vec<String>,
    },
    #[error("person {0} has no REVA AI Studio account")]
    UnknownRecipient(Uuid),
    #[error("the delivery job could not be encoded: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("the notification tables could not be used: {0}")]
    Store(#[from] DbError),
    #[error("the user list could not be read: {0}")]
    Users(#[from] AuthError),
    #[error("the class list could not be read: {0}")]
    Roster(#[from] RosterError),
    #[error("the submissions could not be read: {0}")]
    Submissions(#[from] SubmissionsError),
    #[error("{0}")]
    Retrying(String),
    #[error("notifications are turned off")]
    NothingToTest,
    #[error("email is not set up on this server")]
    MailNotSetUp,
}

impl From<sqlx::Error> for NotificationsError {
    fn from(error: sqlx::Error) -> Self {
        Self::Store(DbError::from(error))
    }
}

impl NotificationsError {
    fn problem(&self) -> Problem {
        match self {
            Self::Invalid(invalid) => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_notification_setting",
                invalid.to_string(),
            ),
            Self::UnknownTeamsChannel { channel, available } => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "unknown_teams_channel",
                if available.is_empty() {
                    format!(
                        "Teams channel {channel} is not set up on this server, and no Teams channel is. Choose email instead."
                    )
                } else {
                    format!(
                        "Teams channel {channel} is not set up on this server. Choose one of: {}.",
                        available.join(", ")
                    )
                },
            ),
            Self::UnknownRecipient(_) => Problem::new(
                StatusCode::NOT_FOUND,
                "unknown_recipient",
                "The person to notify has no REVA AI Studio account.",
            ),
            Self::NothingToTest => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "notifications_off",
                "You have turned notifications off, so there is nowhere to send a test. Choose email or Teams and save first.",
            ),
            Self::MailNotSetUp => Problem::new(
                StatusCode::CONFLICT,
                "email_not_set_up",
                "Email is not set up on this server, so a test cannot be sent by email. Choose Teams, or ask IT to set up email in the server configuration file.",
            ),
            Self::Encode(_)
            | Self::Store(_)
            | Self::Users(_)
            | Self::Roster(_)
            | Self::Submissions(_)
            | Self::Retrying(_) => Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "notifications_unavailable",
                "The notification settings could not be read or saved because the database did not answer. Try again in a minute; if it keeps failing, tell the platform administrator.",
            ),
        }
    }
}

impl IntoResponse for NotificationsError {
    fn into_response(self) -> Response {
        if matches!(
            self,
            Self::Encode(_)
                | Self::Store(_)
                | Self::Users(_)
                | Self::Roster(_)
                | Self::Submissions(_)
        ) {
            tracing::error!(error = %self, "a notifications request failed");
        }
        self.problem().into_response()
    }
}
