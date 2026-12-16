use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, Catalogue, PluginState, Problem};
use studio_ports::inference::InferenceBackend;
use uuid::Uuid;

use crate::domain::{FileName, LabId};
use crate::drafting::{self, DraftBody};
use crate::experiments::{
    self, ChangeNotice, ExperimentBody, ExperimentFields, Private, Readiness,
};
use crate::http::{Files, download, version_path};
use crate::revisions::{self, Copy, Correction};
use crate::team::Acting;

pub(crate) type Drafting = Option<Arc<dyn InferenceBackend>>;
pub(crate) type Seats = crate::experiments::Seats;

#[derive(Serialize)]
pub(crate) struct ExperimentList {
    experiments: Vec<ExperimentBody>,
    readiness: Readiness,
    changes: Option<ChangeNotice>,
}

#[derive(Deserialize)]
pub(crate) struct CopyBody {
    slug: String,
    title: String,
}

#[derive(Serialize)]
pub(crate) struct LabCopied {
    id: LabId,
}

#[derive(Deserialize)]
pub(crate) struct CorrectionBody {
    #[serde(default)]
    note: String,
    #[serde(default)]
    acknowledged_untested: bool,
}

#[derive(Deserialize)]
pub(crate) struct DraftDecision {
    accept: bool,
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    Extension(seats): Extension<Seats>,
    caller: Caller,
    Path(path): Path<(LabId, u32)>,
) -> Result<Json<ExperimentList>, Problem> {
    let path = version_path(path)?;
    let (experiments, readiness) =
        experiments::list(&state, seats.as_deref(), &caller, path).await?;
    let changes = experiments::change_notice(
        state.db.pool(),
        path.0,
        crate::store::stored_number(path.1.get(), "version")?,
    )
    .await?;
    Ok(Json(ExperimentList {
        experiments,
        readiness,
        changes,
    }))
}

pub(crate) async fn add(
    State(state): State<PluginState>,
    Extension(seats): Extension<Seats>,
    caller: Caller,
    Path(path): Path<(LabId, u32)>,
    Json(body): Json<ExperimentFields>,
) -> Result<(StatusCode, Json<ExperimentBody>), Problem> {
    let added =
        experiments::add(&state, seats.as_deref(), &caller, version_path(path)?, body).await?;
    Ok((StatusCode::CREATED, Json(added)))
}

pub(crate) async fn edit(
    State(state): State<PluginState>,
    Extension(seats): Extension<Seats>,
    caller: Caller,
    Path((lab, version, experiment)): Path<(LabId, u32, Uuid)>,
    Json(body): Json<ExperimentFields>,
) -> Result<Json<ExperimentBody>, Problem> {
    let path = version_path((lab, version))?;
    Ok(Json(
        experiments::edit(&state, seats.as_deref(), &caller, path, (experiment, body)).await?,
    ))
}

pub(crate) async fn remove(
    State(state): State<PluginState>,
    caller: Caller,
    Path((lab, version, experiment)): Path<(LabId, u32, Uuid)>,
) -> Result<StatusCode, Problem> {
    let path = version_path((lab, version))?;
    experiments::remove(&state, &caller, path, experiment).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn store_private(
    state: &PluginState,
    files: &Files,
    caller: &Caller,
    (lab, version, experiment): (LabId, u32, Uuid),
    upload: (Private, Bytes),
) -> Result<StatusCode, Problem> {
    let path = version_path((lab, version))?;
    experiments::store_private(
        state,
        files.as_ref(),
        caller,
        path,
        experiment,
        (upload.0, upload.1.to_vec()),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn read_private(
    state: &PluginState,
    files: &Files,
    caller: &Caller,
    (lab, version, experiment): (LabId, u32, Uuid),
    kind: Private,
) -> Result<Response, Problem> {
    let path = version_path((lab, version))?;
    let bytes =
        experiments::read_private(state, files.as_ref(), caller, path, experiment, kind).await?;
    let name = FileName::parse(kind.file()).map_err(crate::error::LabError::from)?;
    Ok(download(&name, bytes))
}

pub(crate) async fn upload_solution(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(path): Path<(LabId, u32, Uuid)>,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    store_private(&state, &files, &caller, path, (Private::Solution, body)).await
}

pub(crate) async fn upload_checks(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(path): Path<(LabId, u32, Uuid)>,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    store_private(&state, &files, &caller, path, (Private::Checks, body)).await
}

pub(crate) async fn fetch_solution(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(path): Path<(LabId, u32, Uuid)>,
) -> Result<Response, Problem> {
    read_private(&state, &files, &caller, path, Private::Solution).await
}

pub(crate) async fn fetch_checks(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(path): Path<(LabId, u32, Uuid)>,
) -> Result<Response, Problem> {
    read_private(&state, &files, &caller, path, Private::Checks).await
}

pub(crate) async fn draft(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    Extension(drafting): Extension<Drafting>,
    caller: Caller,
    Path((lab, version, experiment)): Path<(LabId, u32, Uuid)>,
) -> Result<(StatusCode, Json<DraftBody>), Problem> {
    let path = version_path((lab, version))?;
    let drafted = drafting::draft(
        &state,
        files.as_ref(),
        drafting.as_deref(),
        &caller,
        path,
        experiment,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(drafted)))
}

pub(crate) async fn review_draft(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path((lab, version, experiment)): Path<(LabId, u32, Uuid)>,
) -> Result<Json<DraftBody>, Problem> {
    let path = version_path((lab, version))?;
    Ok(Json(
        drafting::review(&state, files.as_ref(), &caller, path, experiment).await?,
    ))
}

pub(crate) async fn decide_draft(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path((lab, version, experiment)): Path<(LabId, u32, Uuid)>,
    Json(body): Json<DraftDecision>,
) -> Result<StatusCode, Problem> {
    let path = version_path((lab, version))?;
    drafting::decide(
        &state,
        files.as_ref(),
        &caller,
        path,
        experiment,
        body.accept,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn copy(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Path(path): Path<(LabId, u32)>,
    Json(body): Json<CopyBody>,
) -> Result<(StatusCode, Json<LabCopied>), Problem> {
    let acting = Acting::of(&caller, &catalogue, &headers);
    let id = revisions::copy_lab(
        &state,
        files.as_ref(),
        &acting,
        version_path(path)?,
        &Copy {
            slug: &body.slug,
            title: &body.title,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(LabCopied { id })))
}

pub(crate) async fn correct(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(path): Path<(LabId, u32)>,
    Json(body): Json<CorrectionBody>,
) -> Result<(StatusCode, Json<ChangeNotice>), Problem> {
    let notice = revisions::correct(
        &state,
        files.as_ref(),
        &caller,
        version_path(path)?,
        &Correction {
            note: &body.note,
            acknowledged_untested: body.acknowledged_untested,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(notice)))
}
