use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use studio_auth::oidc::OidcError;
use studio_auth::roles::RoleError;
use studio_auth::sealed::SecretStoreError;
use studio_plugin::Problem;

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("{0}")]
    Invalid(String),
    #[error("Save the sign-in settings before testing them.")]
    NoDraft,
    #[error("Test sign-in with these settings and finish the test sign-in before turning them on.")]
    NotTested,
    #[error(
        "Microsoft did not answer as expected for these settings ({0}). Check the tenant ID, issuer and client secret, then test again."
    )]
    Discovery(OidcError),
    #[error("There is no such feature in this studio. Reload the page to see the features it has.")]
    UnknownFeature,
    #[error("{0} is always on: the studio needs it to sign people in and manage them.")]
    AlwaysOn(&'static str),
    #[error("the running work of a feature could not be checked: {0}")]
    Work(String),
    #[error("the settings could not be read or saved: {0}")]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Secrets(#[from] SecretStoreError),
    #[error("a saved setting could not be read: {0}")]
    Corrupt(#[from] serde_json::Error),
    #[error("the HTTP client for connection checks could not be built: {0}")]
    Http(#[from] reqwest::Error),
    #[error("roles given by directory groups could not be handed to the studio: {0}")]
    Roles(#[from] RoleError),
    #[error("The studio could not put these settings in use ({0}). Nothing was saved.")]
    NotUsable(String),
}

impl IntoResponse for SettingsError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            Self::Invalid(_) | Self::NoDraft | Self::NotUsable(_) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "invalid_setting")
            }
            Self::Discovery(_) => (StatusCode::UNPROCESSABLE_ENTITY, "provider_unreachable"),
            Self::NotTested => (StatusCode::CONFLICT, "not_tested"),
            Self::UnknownFeature => (StatusCode::NOT_FOUND, "unknown_feature"),
            Self::AlwaysOn(_) => (StatusCode::CONFLICT, "always_on"),
            Self::Database(_)
            | Self::Secrets(_)
            | Self::Corrupt(_)
            | Self::Http(_)
            | Self::Work(_)
            | Self::Roles(_) => {
                tracing::error!(error = %self, "a settings request failed inside the server");
                return Problem::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "settings_unavailable",
                    "The settings could not be read or saved just now. Nothing was changed. Try again in a minute; if it keeps failing, the server log has the cause.",
                )
                .into_response();
            }
        };
        Problem::new(status, code, self.to_string()).into_response()
    }
}
