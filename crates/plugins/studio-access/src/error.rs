use axum::response::{IntoResponse, Response};
use studio_auth::error::AuthError;
use studio_auth::roles::RoleError;
use studio_plugin::Problem;

#[derive(Debug, thiserror::Error)]
pub(crate) enum AccessError {
    #[error(transparent)]
    Role(#[from] RoleError),
    #[error(transparent)]
    People(#[from] AuthError),
}

impl IntoResponse for AccessError {
    fn into_response(self) -> Response {
        match self {
            Self::Role(error) => Problem::from(error).into_response(),
            Self::People(error) => error.into_response(),
        }
    }
}
