use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use studio_plugin::{Caller, PluginState, Problem};
use uuid::Uuid;

use crate::VIEW_ROSTER;
use crate::request_service as service;
use crate::requests::{
    ApprovalDraft, DeclineDraft, MyGrants, RequestDraft, RequestList, RequestView,
};

pub(crate) async fn mine(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<MyGrants>, Problem> {
    Ok(Json(
        service::mine(state.db.pool(), caller.user(), state.clock.now()).await?,
    ))
}

pub(crate) async fn submit(
    State(state): State<PluginState>,
    caller: Caller,
    Json(draft): Json<RequestDraft>,
) -> Result<(StatusCode, Json<RequestView>), Problem> {
    let request = service::submit(state.db.pool(), caller.user(), draft, state.clock.now()).await?;
    Ok((StatusCode::CREATED, Json(request)))
}

pub(crate) async fn endorsements(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<RequestList>, Problem> {
    Ok(Json(RequestList {
        requests: service::endorsements(state.db.pool(), caller.reach(VIEW_ROSTER)).await?,
    }))
}

pub(crate) async fn endorse(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<Json<RequestView>, Problem> {
    Ok(Json(
        service::endorse(
            state.db.pool(),
            id,
            caller.user(),
            caller.reach(VIEW_ROSTER),
            state.clock.now(),
        )
        .await?,
    ))
}

pub(crate) async fn approvals(
    State(state): State<PluginState>,
) -> Result<Json<RequestList>, Problem> {
    Ok(Json(RequestList {
        requests: service::approvals(state.db.pool()).await?,
    }))
}

pub(crate) async fn approve(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(draft): Json<ApprovalDraft>,
) -> Result<Json<RequestView>, Problem> {
    let decided =
        service::approve(state.db.pool(), id, caller.user(), draft, state.clock.now()).await?;
    tell(&state, &decided);
    Ok(Json(decided))
}

pub(crate) async fn decline(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    draft: Option<Json<DeclineDraft>>,
) -> Result<Json<RequestView>, Problem> {
    let draft = draft.map(|Json(draft)| draft).unwrap_or_default();
    let decided =
        service::decline(state.db.pool(), id, caller.user(), draft, state.clock.now()).await?;
    tell(&state, &decided);
    Ok(Json(decided))
}

fn tell(state: &PluginState, decided: &RequestView) {
    if let Some(notice) = service::notice(decided) {
        state.publish(&notice);
    }
}
