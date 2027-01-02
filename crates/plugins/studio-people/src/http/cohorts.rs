use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use studio_auth::roles::Actor;
use studio_plugin::{Caller, Catalogue, PluginState, Problem, Reach};
use uuid::Uuid;

use crate::cohort::{
    CohortDraft, CohortId, CohortList, CohortRoster, CohortSummary, FacultyMember,
};
use crate::plan::RosterReport;
use crate::service;
use crate::teachers::TeacherDraft;

const REQUEST_ID: &str = "x-request-id";

#[derive(Deserialize)]
pub(crate) struct RosterUpload {
    csv: String,
}

#[derive(Serialize)]
pub(crate) struct FacultyList {
    faculty: Vec<FacultyMember>,
}

pub(crate) async fn list(State(state): State<PluginState>) -> Result<Json<CohortList>, Problem> {
    Ok(Json(
        service::cohorts_within(state.db.pool(), Some(&Reach::Everywhere), state.clock.now())
            .await?,
    ))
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
    caller: Caller,
    Path(cohort): Path<CohortId>,
) -> Result<Json<CohortRoster>, Problem> {
    Ok(Json(
        service::cohort_roster(state.db.pool(), cohort, &caller, state.clock.now()).await?,
    ))
}

pub(crate) async fn preview(
    State(state): State<PluginState>,
    caller: Caller,
    Path(cohort): Path<CohortId>,
    Json(upload): Json<RosterUpload>,
) -> Result<Json<RosterReport>, Problem> {
    Ok(Json(
        service::preview_roster(state.db.pool(), cohort, &caller, &upload.csv).await?,
    ))
}

pub(crate) async fn import(
    State(state): State<PluginState>,
    caller: Caller,
    Path(cohort): Path<CohortId>,
    Json(upload): Json<RosterUpload>,
) -> Result<Json<RosterReport>, Problem> {
    let report = service::import_roster(
        state.db.pool(),
        cohort,
        &caller,
        &upload.csv,
        state.clock.now(),
    )
    .await?;
    Ok(Json(report))
}

pub(crate) async fn remove_student(
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    Path((cohort, roll_number)): Path<(CohortId, String)>,
) -> Result<StatusCode, Problem> {
    service::remove_student(
        state.db.pool(),
        cohort,
        &actor(&caller, &headers),
        &roll_number,
        state.clock.now(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn faculty(
    State(state): State<PluginState>,
) -> Result<Json<FacultyList>, Problem> {
    let faculty = service::faculty(state.db.pool()).await?;
    Ok(Json(FacultyList { faculty }))
}

pub(crate) async fn assign(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Path((cohort, faculty)): Path<(CohortId, Uuid)>,
    draft: Option<Json<TeacherDraft>>,
) -> Result<StatusCode, Problem> {
    let actor = actor(&caller, &headers);
    let Json(draft) = draft.unwrap_or_default();
    service::assign_teacher(
        state.db.pool(),
        &actor,
        &catalogue,
        cohort,
        faculty,
        draft,
        state.clock.now(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn unassign(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Path((cohort, faculty)): Path<(CohortId, Uuid)>,
) -> Result<StatusCode, Problem> {
    let actor = actor(&caller, &headers);
    service::unassign_teacher(
        state.db.pool(),
        &actor,
        &catalogue,
        cohort,
        faculty,
        state.clock.now(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) fn actor<'a>(caller: &'a Caller, headers: &'a HeaderMap) -> Actor<'a> {
    Actor {
        caller,
        request_id: headers
            .get(REQUEST_ID)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default(),
    }
}
