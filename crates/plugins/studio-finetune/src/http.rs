use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::Deserialize;
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

use crate::aidaptiv::files::DataRecipe;
use crate::aidaptiv::service::{self as aidaptiv, DryRun};
use crate::booking::BookingId;
use crate::domain::Engine;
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
    #[serde(default)]
    engine: Engine,
    #[serde(default)]
    booking_id: Option<Uuid>,
    template: Template,
    base_model: String,
    dataset: String,
    lora_rank: u32,
    epochs: u32,
    #[serde(default)]
    data: Option<DataRecipe>,
    #[serde(default)]
    max_seq_len: Option<u32>,
    #[serde(default)]
    continue_from: Option<Uuid>,
}

impl NewRun {
    fn request(body: Result<Json<Self>, JsonRejection>) -> Result<RunRequest, FinetuneError> {
        let Json(body) = body.map_err(|rejection| {
            FinetuneError::Invalid(format!(
                "The run request could not be read: {}",
                rejection.body_text()
            ))
        })?;
        Ok(RunRequest {
            name: body.name,
            engine: body.engine,
            booking: body.booking_id.map(BookingId::from_uuid),
            template: body.template,
            base_model: body.base_model,
            dataset: body.dataset,
            lora_rank: body.lora_rank,
            epochs: body.epochs,
            data: body.data,
            max_seq_len: body.max_seq_len,
            continue_from: body.continue_from.map(RunId::from_uuid),
        })
    }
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
    let request = NewRun::request(body)?;
    let id = service::start(&state, &trainer, &caller, request).await?;
    Ok((StatusCode::CREATED, Json(RunStarted { id })))
}

pub(crate) async fn dry_run(
    Extension(trainer): Shared,
    caller: Caller,
    body: Result<Json<NewRun>, JsonRejection>,
) -> Result<Json<DryRun>, FinetuneError> {
    let request = NewRun::request(body)?;
    Ok(Json(aidaptiv::dry_run(&trainer, &caller, &request).await?))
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
