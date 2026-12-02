use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use studio_plugin::{PluginState, Problem};
use uuid::Uuid;

use crate::cohort::{
    CohortDraft, CohortId, CohortList, CohortRoster, CohortSummary, FacultyMember,
};
use crate::plan::RosterReport;
use crate::service;

#[derive(Deserialize)]
pub(crate) struct RosterUpload {
    csv: String,
}

#[derive(Serialize)]
pub(crate) struct FacultyList {
    faculty: Vec<FacultyMember>,
}

pub(crate) async fn list(State(state): State<PluginState>) -> Result<Json<CohortList>, Problem> {
    Ok(Json(service::cohorts(state.db.pool()).await?))
}

pub(crate) async fn create(
    State(state): State<PluginState>,
    Json(draft): Json<CohortDraft>,
) -> Result<(StatusCode, Json<CohortSummary>), Problem> {
    let cohort = service::create_cohort(state.db.pool(), draft, state.clock.now()).await?;
    Ok((StatusCode::CREATED, Json(cohort)))
}

pub(crate) async fn roster(
    State(state): State<PluginState>,
    Path(cohort): Path<CohortId>,
) -> Result<Json<CohortRoster>, Problem> {
    Ok(Json(service::cohort_roster(state.db.pool(), cohort).await?))
}

pub(crate) async fn preview(
    State(state): State<PluginState>,
    Path(cohort): Path<CohortId>,
    Json(upload): Json<RosterUpload>,
) -> Result<Json<RosterReport>, Problem> {
    Ok(Json(
        service::preview_roster(state.db.pool(), cohort, &upload.csv).await?,
    ))
}

pub(crate) async fn import(
    State(state): State<PluginState>,
    Path(cohort): Path<CohortId>,
    Json(upload): Json<RosterUpload>,
) -> Result<Json<RosterReport>, Problem> {
    let report =
        service::import_roster(state.db.pool(), cohort, &upload.csv, state.clock.now()).await?;
    Ok(Json(report))
}

pub(crate) async fn faculty(
    State(state): State<PluginState>,
) -> Result<Json<FacultyList>, Problem> {
    let faculty = service::faculty(state.db.pool()).await?;
    Ok(Json(FacultyList { faculty }))
}

pub(crate) async fn assign(
    State(state): State<PluginState>,
    Path((cohort, faculty)): Path<(CohortId, Uuid)>,
) -> Result<StatusCode, Problem> {
    service::assign_faculty(state.db.pool(), cohort, faculty, state.clock.now()).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn unassign(
    State(state): State<PluginState>,
    Path((cohort, faculty)): Path<(CohortId, Uuid)>,
) -> Result<StatusCode, Problem> {
    service::unassign_faculty(state.db.pool(), cohort, faculty).await?;
    Ok(StatusCode::NO_CONTENT)
}
