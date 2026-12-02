pub(crate) mod cohorts;
pub(crate) mod teaching;

use axum::Json;
use axum::extract::State;
use studio_plugin::{PluginState, Problem};

use crate::person::{self, RoleList, UserList};
use crate::service;

pub(crate) async fn users(State(state): State<PluginState>) -> Result<Json<UserList>, Problem> {
    let users = service::people(state.db.pool()).await?;
    Ok(Json(UserList { users }))
}

pub(crate) async fn roles() -> Json<RoleList> {
    Json(person::roles())
}
