use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use studio_plugin::{Caller, PluginState, Problem};
use uuid::Uuid;

use crate::batch_requests::{
    self as service, BatchRequestDecision, BatchRequestDraft, BatchRequestList, MyBatch,
    MyBatchRequest,
};

pub(crate) async fn mine(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<MyBatchRequest>, Problem> {
    Ok(Json(service::mine(state.db.pool(), caller.user()).await?))
}

pub(crate) async fn submit(
    State(state): State<PluginState>,
    caller: Caller,
    Json(draft): Json<BatchRequestDraft>,
) -> Result<(StatusCode, Json<MyBatchRequest>), Problem> {
    let mine = service::submit(state.db.pool(), caller.user(), draft, state.clock.now()).await?;
    Ok((StatusCode::CREATED, Json(mine)))
}

pub(crate) async fn open(
    State(state): State<PluginState>,
) -> Result<Json<BatchRequestList>, Problem> {
    Ok(Json(service::open(state.db.pool()).await?))
}

pub(crate) async fn decide(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(decision): Json<BatchRequestDecision>,
) -> Result<Json<BatchRequestList>, Problem> {
    let (list, decided) = service::decide(
        state.db.pool(),
        id,
        caller.user(),
        decision,
        state.clock.now(),
    )
    .await?;
    state.publish(&decided.notice());
    Ok(Json(list))
}

pub(crate) async fn my_batch(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<MyBatch>, Problem> {
    Ok(Json(
        service::my_batch(state.db.pool(), caller.user()).await?,
    ))
}

pub(crate) async fn ask_to_join(
    State(state): State<PluginState>,
    caller: Caller,
    Json(draft): Json<BatchRequestDraft>,
) -> Result<(StatusCode, Json<MyBatch>), Problem> {
    if service::my_batch(state.db.pool(), caller.user())
        .await?
        .in_batch
    {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "already_in_batch",
            "You are already in a batch, so there is nothing to ask for.",
        ));
    }
    service::submit(state.db.pool(), caller.user(), draft, state.clock.now()).await?;
    Ok((
        StatusCode::CREATED,
        Json(service::my_batch(state.db.pool(), caller.user()).await?),
    ))
}
