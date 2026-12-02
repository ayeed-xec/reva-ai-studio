use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use time::OffsetDateTime;

use crate::capacity::Capacity;
use crate::domain::{AssignmentId, CohortId, Lab, LabId, LabSlug, LabTitle, Summary};
use crate::error::LabError;
use crate::http::{
    ClassSlotBody, Files, ManifestFields, download, file_name, version_of, version_path,
};
use crate::service::{self, VersionFiles};
use crate::store::AssignmentRow;

#[derive(Serialize)]
pub(crate) struct LabList {
    labs: Vec<LabSummary>,
}

#[derive(Serialize)]
struct LabSummary {
    id: LabId,
    slug: String,
    title: String,
    latest_version: u32,
    latest_published: bool,
    assignments: i64,
}

#[derive(Deserialize)]
pub(crate) struct NewLab {
    slug: String,
    title: String,
    #[serde(default)]
    summary: String,
    manifest: ManifestFields,
}

#[derive(Serialize)]
pub(crate) struct LabCreated {
    id: LabId,
}

#[derive(Serialize)]
pub(crate) struct LabDetail {
    id: LabId,
    slug: String,
    title: String,
    summary: String,
    versions: Vec<VersionBody>,
    assignments: Vec<AssignmentBody>,
}

#[derive(Serialize)]
struct VersionBody {
    number: u32,
    manifest: ManifestFields,
    #[serde(with = "time::serde::rfc3339::option")]
    published_at: Option<OffsetDateTime>,
    files: Vec<String>,
}

#[derive(Serialize)]
struct AssignmentBody {
    id: AssignmentId,
    version: u32,
    cohort_id: CohortId,
    capacity: Capacity,
    #[serde(with = "time::serde::rfc3339")]
    opens_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    due_at: OffsetDateTime,
    class_slot: Option<ClassSlotBody>,
}

#[derive(Serialize)]
pub(crate) struct VersionStarted {
    number: u32,
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<LabList>, Problem> {
    let labs = service::labs_of(&state, caller.user())
        .await?
        .into_iter()
        .map(|lab| {
            Ok(LabSummary {
                id: lab.id,
                slug: lab.slug,
                title: lab.title,
                latest_version: version_of(lab.latest_version)?,
                latest_published: lab.latest_published_at.is_some(),
                assignments: lab.assignments,
            })
        })
        .collect::<Result<_, Problem>>()?;
    Ok(Json(LabList { labs }))
}

pub(crate) async fn create(
    State(state): State<PluginState>,
    caller: Caller,
    Json(body): Json<NewLab>,
) -> Result<(StatusCode, Json<LabCreated>), Problem> {
    let lab = Lab {
        id: LabId::generate(),
        slug: LabSlug::parse(&body.slug).map_err(LabError::from)?,
        title: LabTitle::parse(&body.title).map_err(LabError::from)?,
        summary: Summary::parse(&body.summary).map_err(LabError::from)?,
    };
    let manifest = body.manifest.manifest()?;
    service::create_lab(&state, caller.user(), &lab, &manifest).await?;
    Ok((StatusCode::CREATED, Json(LabCreated { id: lab.id })))
}

fn version_body(entry: &VersionFiles) -> VersionBody {
    VersionBody {
        number: entry.version.number.get(),
        manifest: ManifestFields::of(&entry.version.manifest),
        published_at: entry.version.published_at,
        files: entry.files.iter().map(ToString::to_string).collect(),
    }
}

fn assignment_body(row: AssignmentRow) -> Result<AssignmentBody, Problem> {
    Ok(AssignmentBody {
        id: row.id,
        version: version_of(row.version)?,
        cohort_id: row.cohort_id,
        capacity: row.capacity,
        opens_at: row.opens_at,
        due_at: row.due_at,
        class_slot: ClassSlotBody::joined(
            row.class_slot_id,
            row.cohort_id,
            row.class_name,
            (row.starts_at, row.ends_at),
        ),
    })
}

pub(crate) async fn detail(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(lab): Path<LabId>,
) -> Result<Json<LabDetail>, Problem> {
    let detail = service::lab_detail(&state, files.as_ref(), caller.user(), lab).await?;
    Ok(Json(LabDetail {
        id: detail.lab.id,
        slug: detail.lab.slug.to_string(),
        title: detail.lab.title.to_string(),
        summary: detail.lab.summary.to_string(),
        versions: detail.versions.iter().map(version_body).collect(),
        assignments: detail
            .assignments
            .into_iter()
            .map(assignment_body)
            .collect::<Result<_, _>>()?,
    }))
}

pub(crate) async fn start_version(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(lab): Path<LabId>,
) -> Result<(StatusCode, Json<VersionStarted>), Problem> {
    let number = service::start_version(&state, files.as_ref(), caller.user(), lab).await?;
    Ok((
        StatusCode::CREATED,
        Json(VersionStarted {
            number: number.get(),
        }),
    ))
}

pub(crate) async fn edit_manifest(
    State(state): State<PluginState>,
    caller: Caller,
    Path(path): Path<(LabId, u32)>,
    Json(body): Json<ManifestFields>,
) -> Result<StatusCode, Problem> {
    let (lab, number) = version_path(path)?;
    let manifest = body.manifest()?;
    service::edit_manifest(&state, caller.user(), lab, number, &manifest).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn upload(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path((lab, version, name)): Path<(LabId, u32, String)>,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    let version = version_path((lab, version))?;
    let name = file_name(&name)?;
    service::store_file(
        &state,
        files.as_ref(),
        caller.user(),
        version,
        &name,
        body.to_vec(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn remove(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path((lab, version, name)): Path<(LabId, u32, String)>,
) -> Result<StatusCode, Problem> {
    let version = version_path((lab, version))?;
    let name = file_name(&name)?;
    service::remove_file(&state, files.as_ref(), caller.user(), version, &name).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn fetch(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path((lab, version, name)): Path<(LabId, u32, String)>,
) -> Result<Response, Problem> {
    let version = version_path((lab, version))?;
    let name = file_name(&name)?;
    let bytes =
        service::read_own_file(&state, files.as_ref(), caller.user(), version, &name).await?;
    Ok(download(&name, bytes))
}
