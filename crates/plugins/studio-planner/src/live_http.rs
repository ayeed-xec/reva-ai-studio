use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::events::{Decision, DecisionKind};
use studio_plugin::{Caller, PluginState, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::MANAGE;
use crate::error::PlannerError;
use crate::http::Wired;
use crate::live::store;
use crate::live::{
    Attendance, AttendanceUpdate, ClassSummary, LiveClass, LiveMessage, MessageRequest,
    MinutesRequest, RowsOutcome, RowsRequest, SwapRequest,
};
use crate::service::{self, Actor, Ctx, PracticeSummary};

fn ctx<'a>(state: &'a PluginState, wiring: &'a crate::http::Wiring) -> Ctx<'a> {
    Ctx {
        pool: state.db.pool(),
        directory: wiring.directory.as_ref(),
    }
}

fn actor(caller: &Caller) -> Actor {
    Actor {
        id: caller.user().as_uuid(),
        manager: caller.holds(MANAGE),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NewEnd {
    #[serde(with = "time::serde::rfc3339")]
    ends_at: OffsetDateTime,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Messages {
    messages: Vec<LiveMessage>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Classes {
    classes: Vec<ClassSummary>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MessageFilter {
    lab_id: Option<Uuid>,
}

pub(crate) async fn classes(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
) -> Result<Json<Classes>, PlannerError> {
    let classes =
        store::my_classes(ctx(&state, &wiring), actor(&caller), state.clock.now()).await?;
    Ok(Json(Classes { classes }))
}

pub(crate) async fn live(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<Json<LiveClass>, PlannerError> {
    store::live(ctx(&state, &wiring), actor(&caller), id, state.clock.now())
        .await
        .map(Json)
}

pub(crate) async fn message(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<MessageRequest>,
) -> Result<Json<LiveMessage>, PlannerError> {
    let sent = store::send_message(
        ctx(&state, &wiring),
        actor(&caller),
        id,
        request.student_id,
        &request.body,
        state.clock.now(),
    )
    .await?;
    state.publish(
        &Decision {
            recipient: UserId::from_uuid(sent.student_id),
            kind: DecisionKind::MentorMessage,
            reference: sent.id.to_string(),
            what: sent.title.clone(),
            detail: sent.body.clone(),
        }
        .notice(),
    );
    Ok(Json(sent))
}

pub(crate) async fn swap(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<SwapRequest>,
) -> Result<StatusCode, PlannerError> {
    store::swap(
        ctx(&state, &wiring),
        actor(&caller),
        id,
        request.first_student_id,
        request.second_student_id,
        state.clock.now(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn extend(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<MinutesRequest>,
) -> Result<Json<NewEnd>, PlannerError> {
    let ends_at = store::extend(
        ctx(&state, &wiring),
        actor(&caller),
        id,
        request.student_id,
        request.minutes,
        state.clock.now(),
    )
    .await?;
    Ok(Json(NewEnd { ends_at }))
}

pub(crate) async fn spare(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<MinutesRequest>,
) -> Result<Json<NewEnd>, PlannerError> {
    let now = state.clock.now();
    let ends_at = store::spare(
        ctx(&state, &wiring),
        actor(&caller),
        id,
        request.student_id,
        request.minutes,
        now,
    )
    .await?;
    crate::seat_jobs::keep_ticking(state.db.pool(), now).await?;
    Ok(Json(NewEnd { ends_at }))
}

pub(crate) async fn attendance(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<Json<Attendance>, PlannerError> {
    store::attendance(ctx(&state, &wiring), actor(&caller), id, state.clock.now())
        .await
        .map(Json)
}

pub(crate) async fn save_attendance(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(update): Json<AttendanceUpdate>,
) -> Result<Json<Attendance>, PlannerError> {
    store::save_attendance(
        ctx(&state, &wiring),
        actor(&caller),
        id,
        &update,
        state.clock.now(),
    )
    .await
    .map(Json)
}

pub(crate) async fn mark_rows(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<RowsRequest>,
) -> Result<Json<RowsOutcome>, PlannerError> {
    store::mark_rows(
        ctx(&state, &wiring),
        actor(&caller),
        id,
        &request,
        state.clock.now(),
    )
    .await
    .map(Json)
}

pub(crate) async fn my_messages(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Query(filter): Query<MessageFilter>,
) -> Result<Json<Messages>, PlannerError> {
    let messages =
        store::messages_for(ctx(&state, &wiring), caller.user().as_uuid(), filter.lab_id).await?;
    Ok(Json(Messages { messages }))
}

pub(crate) async fn practice(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
) -> Result<Json<PracticeSummary>, PlannerError> {
    service::practice(ctx(&state, &wiring), actor(&caller), state.clock.now())
        .await
        .map(Json)
}

#[derive(Serialize)]
pub(crate) struct MyNextTurn {
    turn: Option<crate::seats::store::NextTurn>,
}

pub(crate) async fn next_turn(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
) -> Result<Json<MyNextTurn>, PlannerError> {
    let turn = crate::seats::store::next_turn(
        state.db.pool(),
        wiring.directory.as_ref(),
        caller.user().as_uuid(),
        state.clock.now(),
    )
    .await?;
    Ok(Json(MyNextTurn { turn }))
}
