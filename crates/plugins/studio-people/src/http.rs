pub(crate) mod cohorts;
pub(crate) mod compute;
pub(crate) mod teaching;

use axum::Json;
use axum::extract::State;
use studio_plugin::{PluginState, Problem};

use crate::person::UserList;
use crate::service;

pub(crate) async fn users(State(state): State<PluginState>) -> Result<Json<UserList>, Problem> {
    let users = service::people(state.db.pool(), state.clock.now()).await?;
    Ok(Json(UserList { users }))
}
