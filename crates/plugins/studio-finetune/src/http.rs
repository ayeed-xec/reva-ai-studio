use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::Deserialize;
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

use crate::booking::BookingId;
use crate::error::FinetuneError;
use crate::run::RunId;
use crate::service::{self, RunRequest, Trainer};
use crate::template::Template;
use crate::view::{RunDetail, RunList, RunOptions, RunStarted};

type Shared = Extension<Arc<Trainer>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewRun {
    name: String,
    booking_id: Uuid,
    template: Template,
    base_model: String,
    dataset: String,
    lora_rank: u32,
    epochs: u32,
}

pub(crate) async fn options(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
) -> Result<Json<RunOptions>, FinetuneError> {
    Ok(Json(service::options(&state, &trainer, &caller).await?))
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
) -> Result<Json<RunList>, FinetuneError> {
    Ok(Json(service::list(&state, &trainer, &caller).await?))
}

pub(crate) async fn start(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
    body: Result<Json<NewRun>, JsonRejection>,
) -> Result<(StatusCode, Json<RunStarted>), FinetuneError> {
    let Json(body) = body.map_err(|rejection| {
        FinetuneError::Invalid(format!(
            "The run request could not be read: {}",
            rejection.body_text()
        ))
    })?;
    let request = RunRequest {
        name: body.name,
        booking: BookingId::from_uuid(body.booking_id),
        template: body.template,
        base_model: body.base_model,
        dataset: body.dataset,
        lora_rank: body.lora_rank,
        epochs: body.epochs,
    };
    let id = service::start(&state, &trainer, &caller, request).await?;
    Ok((StatusCode::CREATED, Json(RunStarted { id })))
}

pub(crate) async fn detail(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Json<RunDetail>, FinetuneError> {
    let id = RunId::parse(&id).ok_or(FinetuneError::NotFound)?;
    Ok(Json(service::detail(&state, &trainer, &caller, id).await?))
}

pub(crate) async fn stop(
    State(state): State<PluginState>,
    Extension(trainer): Shared,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<StatusCode, FinetuneError> {
    let id = RunId::parse(&id).ok_or(FinetuneError::NotFound)?;
    service::stop(&state, &trainer, &caller, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
