use std::sync::Arc;

use axum::extract::{Path, State};
use axum::response::Response;
use axum::{Extension, Json};
use serde::Serialize;
use studio_plugin::{Caller, PluginState, Problem};
use studio_ports::roster::Roster;
use time::OffsetDateTime;

use crate::domain::{AssignmentId, CohortId, LabId, Rung, RuntimeKind};
use crate::http::{ClassSlotBody, Files, ManifestFields, download, file_name, version_of};
use crate::service::{self, Learner};
use crate::store::{OpenLabRow, read_manifest};

type Classes = Arc<dyn Roster>;

#[derive(Serialize)]
pub(crate) struct AssignedLabs {
    labs: Vec<AssignedLab>,
}

#[derive(Serialize)]
struct AssignedLab {
    assignment_id: AssignmentId,
    lab_id: LabId,
    cohort_id: CohortId,
    slug: String,
    title: String,
    version: u32,
    rung: Rung,
    runtime: RuntimeKind,
    #[serde(with = "time::serde::rfc3339")]
    opens_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    due_at: OffsetDateTime,
    class_slot: Option<ClassSlotBody>,
}

#[derive(Serialize)]
pub(crate) struct LabPage {
    lab: AssignedLab,
    summary: String,
    manifest: ManifestFields,
    files: Vec<String>,
}

fn assigned(row: &OpenLabRow) -> Result<AssignedLab, Problem> {
    Ok(AssignedLab {
        assignment_id: row.id,
        lab_id: row.lab_id,
        cohort_id: row.cohort_id,
        slug: row.slug.clone(),
        title: row.title.clone(),
        version: version_of(row.version)?,
        rung: row.rung,
        runtime: row.runtime,
        opens_at: row.opens_at,
        due_at: row.due_at,
        class_slot: ClassSlotBody::joined(
            row.class_slot_id,
            row.cohort_id,
            row.class_name.clone(),
            (row.starts_at, row.ends_at),
        ),
    })
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    Extension(roster): Extension<Classes>,
    caller: Caller,
) -> Result<Json<AssignedLabs>, Problem> {
    let learner = Learner {
        caller: &caller,
        roster: roster.as_ref(),
    };
    let labs = service::open_labs(&state, &learner)
        .await?
        .iter()
        .map(assigned)
        .collect::<Result<_, _>>()?;
    Ok(Json(AssignedLabs { labs }))
}

pub(crate) async fn page(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    Extension(roster): Extension<Classes>,
    caller: Caller,
    Path(assignment): Path<AssignmentId>,
) -> Result<Json<LabPage>, Problem> {
    let learner = Learner {
        caller: &caller,
        roster: roster.as_ref(),
    };
    let open = service::open_lab(&state, files.as_ref(), &learner, assignment).await?;
    let row = &open.row;
    let manifest = read_manifest(
        row.rung,
        row.runtime,
        row.memory_mb,
        row.input_tokens,
        row.output_tokens,
    )?;
    Ok(Json(LabPage {
        lab: assigned(row)?,
        summary: row.summary.clone(),
        manifest: ManifestFields::of(&manifest),
        files: open.files.iter().map(ToString::to_string).collect(),
    }))
}

pub(crate) async fn fetch(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    Extension(roster): Extension<Classes>,
    caller: Caller,
    Path((assignment, name)): Path<(AssignmentId, String)>,
) -> Result<Response, Problem> {
    let name = file_name(&name)?;
    let learner = Learner {
        caller: &caller,
        roster: roster.as_ref(),
    };
    let bytes =
        service::read_open_file(&state, files.as_ref(), &learner, assignment, &name).await?;
    Ok(download(&name, bytes))
}
