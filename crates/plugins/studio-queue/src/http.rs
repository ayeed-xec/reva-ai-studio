use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::de::DeserializeOwned;
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

use crate::domain::WindowState;
use crate::error::QueueError;
use crate::service::{self, Experiments, JobRequest};
use crate::spec::JobId;
use crate::view::{Board, Created, WaitingList, WindowDecisionRow};
use crate::windows::{self, WindowRequest};

type Shared = Extension<Arc<Experiments>>;

pub(crate) async fn board(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
) -> Result<Json<Board>, QueueError> {
    Ok(Json(service::board(&state, &desk, &caller).await?))
}

pub(crate) async fn waiting(
    State(state): State<PluginState>,
    Extension(desk): Shared,
) -> Result<Json<WaitingList>, QueueError> {
    Ok(Json(service::waiting(&state, &desk).await?))
}

pub(crate) async fn submit(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    body: Result<Json<JobRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<Created<JobId>>), QueueError> {
    let id = service::submit(&state, &desk, &caller, read(body)?).await?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

pub(crate) async fn delete(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<StatusCode, QueueError> {
    let id = JobId::parse(&id).ok_or(QueueError::NotFound)?;
    service::delete(&state, &caller, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn stop(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<StatusCode, QueueError> {
    let id = JobId::parse(&id).ok_or(QueueError::NotFound)?;
    service::stop(&state, &desk, &caller, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn resume(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<StatusCode, QueueError> {
    let id = JobId::parse(&id).ok_or(QueueError::NotFound)?;
    service::resume(&state, &desk, &caller, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn request_window(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    body: Result<Json<WindowRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<Created<Uuid>>), QueueError> {
    let id = windows::request_window(&state, &desk, &caller, read(body)?).await?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

pub(crate) async fn window_requests(
    State(state): State<PluginState>,
) -> Result<Json<Vec<WindowDecisionRow>>, QueueError> {
    Ok(Json(windows::window_requests(&state).await?))
}

pub(crate) async fn approve(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<StatusCode, QueueError> {
    let id = Uuid::parse_str(&id).map_err(|_| QueueError::NotFound)?;
    windows::decide_window(&state, &caller, id, WindowState::Approved).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn decline(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<StatusCode, QueueError> {
    let id = Uuid::parse_str(&id).map_err(|_| QueueError::NotFound)?;
    windows::decide_window(&state, &caller, id, WindowState::Declined).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn read<T: DeserializeOwned>(body: Result<Json<T>, JsonRejection>) -> Result<T, QueueError> {
    body.map(|Json(body)| body).map_err(|rejection| {
        QueueError::Invalid(format!(
            "The request could not be read: {}",
            rejection.body_text()
        ))
    })
}
