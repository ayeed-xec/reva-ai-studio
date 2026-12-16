use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use time::OffsetDateTime;

use crate::capacity::{AssignmentWindow, Capacity, CapacityCheck, ClassSlot, TimeSlot};
use crate::domain::{AssignmentId, ClassName, ClassSlotId, CohortId, LabId};
use crate::error::LabError;
use crate::http::{ClassSlotBody, Files, version_path};
use crate::service::{self, Publication};

#[derive(Serialize)]
pub(crate) struct ClassSlotList {
    class_slots: Vec<ClassSlotBody>,
}

#[derive(Deserialize)]
pub(crate) struct NewClassSlot {
    cohort_id: CohortId,
    name: String,
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    ends_at: OffsetDateTime,
}

#[derive(Deserialize)]
pub(crate) struct CapacityQuery {
    class_slot: Option<ClassSlotId>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum CapacityState {
    Ready,
    Reserved,
    Conflict,
}

#[derive(Serialize)]
pub(crate) struct CapacityAnswer {
    state: CapacityState,
    conflict: Option<HeldSlice>,
}

#[derive(Serialize)]
struct HeldSlice {
    class_name: String,
    lab_title: String,
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    ends_at: OffsetDateTime,
}

#[derive(Deserialize)]
pub(crate) struct NewAssignment {
    #[serde(default)]
    acknowledged_untested: bool,
    cohort_id: CohortId,
    class_slot_id: Option<ClassSlotId>,
    #[serde(with = "time::serde::rfc3339")]
    opens_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    due_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct AssignmentCreated {
    id: AssignmentId,
    capacity: Capacity,
}

pub(crate) async fn class_slots(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<ClassSlotList>, Problem> {
    let slots = service::class_slots(&state, &caller).await?;
    Ok(Json(ClassSlotList {
        class_slots: slots.iter().map(ClassSlotBody::of).collect(),
    }))
}

pub(crate) async fn add_class_slot(
    State(state): State<PluginState>,
    caller: Caller,
    Json(body): Json<NewClassSlot>,
) -> Result<(StatusCode, Json<ClassSlotBody>), Problem> {
    let slot = ClassSlot {
        id: ClassSlotId::generate(),
        cohort: body.cohort_id,
        name: ClassName::parse(&body.name).map_err(LabError::from)?,
        period: TimeSlot::new(body.starts_at, body.ends_at).map_err(LabError::from)?,
    };
    service::add_class_slot(&state, &caller, &slot).await?;
    Ok((StatusCode::CREATED, Json(ClassSlotBody::of(&slot))))
}

pub(crate) async fn capacity(
    State(state): State<PluginState>,
    caller: Caller,
    Path(path): Path<(LabId, u32)>,
    Query(query): Query<CapacityQuery>,
) -> Result<Json<CapacityAnswer>, Problem> {
    let check = service::capacity(&state, &caller, version_path(path)?, query.class_slot).await?;
    let answer = match check {
        CapacityCheck::Ready => CapacityAnswer {
            state: CapacityState::Ready,
            conflict: None,
        },
        CapacityCheck::Reserved => CapacityAnswer {
            state: CapacityState::Reserved,
            conflict: None,
        },
        CapacityCheck::Conflict(held) => CapacityAnswer {
            state: CapacityState::Conflict,
            conflict: Some(HeldSlice {
                class_name: held.class_name.to_string(),
                lab_title: held.lab_title.to_string(),
                starts_at: held.period.starts_at(),
                ends_at: held.period.ends_at(),
            }),
        },
    };
    Ok(Json(answer))
}

pub(crate) async fn publish(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(path): Path<(LabId, u32)>,
    Json(body): Json<NewAssignment>,
) -> Result<(StatusCode, Json<AssignmentCreated>), Problem> {
    let publication = Publication {
        acknowledged_untested: body.acknowledged_untested,
        cohort: body.cohort_id,
        class_slot: body.class_slot_id,
        window: AssignmentWindow::new(body.opens_at, body.due_at).map_err(LabError::from)?,
    };
    let (id, capacity) = service::publish(
        &state,
        files.as_ref(),
        &caller,
        version_path(path)?,
        &publication,
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(AssignmentCreated { id, capacity }),
    ))
}
