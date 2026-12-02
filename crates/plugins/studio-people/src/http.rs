use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Serialize;
use studio_auth::service;
use studio_auth::user::UserSummary;
use studio_plugin::{PluginState, Problem};

#[derive(Serialize)]
pub(crate) struct UserList {
    users: Vec<UserSummary>,
}

pub(crate) async fn users(State(state): State<PluginState>) -> Result<Json<UserList>, Problem> {
    let users = service::users(state.db.pool()).await.map_err(|error| {
        tracing::error!(%error, "the user list could not be read");
        Problem::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "users_unavailable",
            "The user list could not be read from the database. Try again in a minute; if it keeps failing, check the server log.",
        )
    })?;
    Ok(Json(UserList { users }))
}
