use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

use crate::class::service::{self, ClassRunRequest, DatasetUpload};
use crate::class::view::{Created, DatasetList, LabWindowList};
use crate::class::windows::{self, WindowRequest};
use crate::error::FinetuneError;
use crate::service::Trainer;
use crate::view::RunStarted;

type Shared = Extension<Arc<Trainer>>;

fn body<T>(body: Result<Json<T>, JsonRejection>, what: &str) -> Result<T, FinetuneError> {
    body.map(|Json(body)| body).map_err(|rejection| {
        FinetuneError::Invalid(format!(
            "The {what} could not be read: {}",
            rejection.body_text()
        ))
    })
}

pub(crate) async fn submit(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
    request: Result<Json<ClassRunRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<RunStarted>), FinetuneError> {
    let request = body(request, "run request")?;
    let id = service::submit(&state, &trainer, &caller, request).await?;
    Ok((StatusCode::CREATED, Json(RunStarted { id })))
}

pub(crate) async fn datasets(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
) -> Result<Json<DatasetList>, FinetuneError> {
    let (datasets, library) = service::datasets(&state, &trainer, &caller).await?;
    Ok(Json(DatasetList { datasets, library }))
}

pub(crate) async fn upload(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
    upload: Result<Json<DatasetUpload>, JsonRejection>,
) -> Result<(StatusCode, Json<Created>), FinetuneError> {
    let upload = body(upload, "dataset")?;
    let id = service::upload(&state, &trainer, &caller, upload).await?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

pub(crate) async fn lab_windows(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
) -> Result<Json<LabWindowList>, FinetuneError> {
    Ok(Json(LabWindowList {
        windows: windows::list(&state, &trainer, &caller).await?,
    }))
}

pub(crate) async fn open_lab_window(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
    request: Result<Json<WindowRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<Created>), FinetuneError> {
    let request = body(request, "lab window request")?;
    let id = windows::open(&state, &trainer, &caller, request).await?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

pub(crate) async fn close_lab_window(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<StatusCode, FinetuneError> {
    let id = Uuid::parse_str(&id).map_err(|_| FinetuneError::WindowNotFound)?;
    windows::close(&state, &trainer, &caller, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
