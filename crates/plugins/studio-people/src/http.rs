pub(crate) mod batch;
pub(crate) mod cohorts;
pub(crate) mod compute;
pub(crate) mod teaching;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use studio_auth::roles::{self, NewPerson};
use studio_auth::user::UserId;
use studio_plugin::events::AccountDisabled;
use studio_plugin::{Caller, Catalogue, PluginState, Problem};
use uuid::Uuid;

use crate::person::UserList;
use crate::service;

#[derive(Serialize)]
pub(crate) struct AddedPerson {
    id: UserId,
}

#[derive(Deserialize)]
pub(crate) struct SignInSwitch {
    disabled: bool,
}

pub(crate) async fn users(State(state): State<PluginState>) -> Result<Json<UserList>, Problem> {
    let users = service::people(state.db.pool(), state.clock.now()).await?;
    Ok(Json(UserList { users }))
}

pub(crate) async fn add(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Json(person): Json<NewPerson>,
) -> Result<(StatusCode, Json<AddedPerson>), Problem> {
    let id = roles::add_person(
        state.db.pool(),
        &cohorts::actor(&caller, &headers),
        &catalogue,
        person,
        state.clock.now(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(AddedPerson { id })))
}

pub(crate) async fn set_disabled(
    State(state): State<PluginState>,
    caller: Caller,
    Path(user): Path<Uuid>,
    Json(switch): Json<SignInSwitch>,
) -> Result<StatusCode, Problem> {
    service::set_disabled(
        state.db.pool(),
        &caller,
        UserId::from_uuid(user),
        switch.disabled,
        state.clock.now(),
    )
    .await?;
    if switch.disabled {
        state.publish(&AccountDisabled {
            user: studio_plugin::UserId::from_uuid(user),
        });
    }
    Ok(StatusCode::NO_CONTENT)
}
