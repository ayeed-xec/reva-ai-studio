use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::Serialize;
use studio_plugin::{Caller, PluginState};
use studio_ports::inference::InferenceBackend;
use uuid::Uuid;

use crate::audit::{AuditPage, AuditQuery, PageQuery};
use crate::backups::{self, Backups};
use crate::catalogue::{self, Catalogue};
use crate::error::AdminError;
use crate::people::Person;
use crate::service;
use crate::settings::{SettingsForm, SettingsView};
use crate::switch::{ResolutionForm, SwitchForm, SwitchView};

type Inference = Arc<dyn InferenceBackend>;

#[derive(Serialize)]
pub(crate) struct SwitchList {
    switches: Vec<SwitchView>,
}

#[derive(Serialize)]
pub(crate) struct AdminContact {
    contact: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct ActorList {
    actors: Vec<Person>,
}

pub(crate) async fn settings(
    State(state): State<PluginState>,
) -> Result<Json<SettingsView>, AdminError> {
    Ok(Json(service::settings(&state).await?))
}

pub(crate) async fn contact(
    State(state): State<PluginState>,
) -> Result<Json<AdminContact>, AdminError> {
    Ok(Json(AdminContact {
        contact: service::contact(&state).await?,
    }))
}

pub(crate) async fn save_settings(
    State(state): State<PluginState>,
    caller: Caller,
    Json(form): Json<SettingsForm>,
) -> Result<Json<SettingsView>, AdminError> {
    Ok(Json(service::save_settings(&state, &caller, form).await?))
}

pub(crate) async fn catalogue(Extension(inference): Extension<Inference>) -> Json<Catalogue> {
    Json(catalogue::read(inference.as_ref()).await)
}

pub(crate) async fn switches(
    State(state): State<PluginState>,
) -> Result<Json<SwitchList>, AdminError> {
    Ok(Json(SwitchList {
        switches: service::switches(&state).await?,
    }))
}

pub(crate) async fn request_switch(
    State(state): State<PluginState>,
    Extension(inference): Extension<Inference>,
    caller: Caller,
    Json(form): Json<SwitchForm>,
) -> Result<(StatusCode, Json<SwitchView>), AdminError> {
    let switch = service::request_switch(&state, inference.as_ref(), &caller, form).await?;
    Ok((StatusCode::CREATED, Json(switch)))
}

pub(crate) async fn resolve_switch(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(form): Json<ResolutionForm>,
) -> Result<Json<SwitchView>, AdminError> {
    Ok(Json(
        service::resolve_switch(&state, &caller, id, form).await?,
    ))
}

pub(crate) async fn audit(
    State(state): State<PluginState>,
    Query(query): Query<AuditQuery>,
    Query(page): Query<PageQuery>,
) -> Result<Json<AuditPage>, AdminError> {
    Ok(Json(service::audit_page(&state, &query, &page).await?))
}

pub(crate) async fn actors(
    State(state): State<PluginState>,
) -> Result<Json<ActorList>, AdminError> {
    Ok(Json(ActorList {
        actors: service::actors(&state).await?,
    }))
}

pub(crate) async fn export_audit(
    State(state): State<PluginState>,
    Query(query): Query<AuditQuery>,
) -> Result<impl IntoResponse, AdminError> {
    let document = service::export_audit(&state, &query).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"audit-log.csv\"",
            ),
        ],
        document,
    ))
}

pub(crate) async fn backups(State(state): State<PluginState>) -> Result<Json<Backups>, AdminError> {
    Ok(Json(
        backups::read(state.db.pool(), state.clock.now()).await?,
    ))
}
