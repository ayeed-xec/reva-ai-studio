use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

use crate::actions::{self, Action, Plan};
use crate::areas::{self, AreaView};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::runbooks::{NewRun, RUNBOOKS, RunView, Runbook};
use crate::service::{self, ActionRecord, Confirmation};

#[derive(Debug, Serialize)]
pub(crate) struct AreaList {
    areas: Vec<AreaView>,
    dry_run_only: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PreviewRequest {
    action: Action,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ApplyRequest {
    action: Action,
    fingerprint: String,
    reason: String,
    typed_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct History {
    actions: Vec<ActionRecord>,
}

#[derive(Debug, Serialize)]
pub(crate) struct RunbookList {
    runbooks: &'static [Runbook],
    runs: Vec<RunView>,
}

pub(crate) async fn areas(Extension(console): Extension<Arc<Console>>) -> Json<AreaList> {
    Json(AreaList {
        areas: areas::overview(),
        dry_run_only: console.dry_run_only,
    })
}

pub(crate) async fn preview(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
    Json(request): Json<PreviewRequest>,
) -> Result<Json<Plan>, ConsoleFailure> {
    Ok(Json(
        actions::prepare(&console, &request.action, state.clock.now()).await?,
    ))
}

pub(crate) async fn apply(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
    caller: Caller,
    Json(request): Json<ApplyRequest>,
) -> Result<Json<ActionRecord>, ConsoleFailure> {
    let confirmation = Confirmation {
        action: request.action,
        fingerprint: request.fingerprint,
        reason: request.reason,
        typed_name: request.typed_name,
    };
    Ok(Json(
        service::apply(&state, &console, &caller, confirmation).await?,
    ))
}

pub(crate) async fn history(
    State(state): State<PluginState>,
) -> Result<Json<History>, ConsoleFailure> {
    Ok(Json(History {
        actions: service::history(&state).await?,
    }))
}

pub(crate) async fn runbooks(
    State(state): State<PluginState>,
) -> Result<Json<RunbookList>, ConsoleFailure> {
    Ok(Json(RunbookList {
        runbooks: &RUNBOOKS,
        runs: service::runs(&state).await?,
    }))
}

pub(crate) async fn start_run(
    State(state): State<PluginState>,
    caller: Caller,
    Json(request): Json<NewRun>,
) -> Result<(StatusCode, Json<RunView>), ConsoleFailure> {
    Ok((
        StatusCode::CREATED,
        Json(service::start_run(&state, &caller, &request).await?),
    ))
}

pub(crate) async fn finish_step(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<Json<RunView>, ConsoleFailure> {
    Ok(Json(service::finish_step(&state, &caller, id).await?))
}
