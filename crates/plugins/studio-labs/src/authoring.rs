use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, Catalogue, PluginState, Problem};
use time::OffsetDateTime;

use crate::capacity::Capacity;
use crate::domain::{AssignmentId, CohortId, Lab, LabId, LabSlug, LabTitle, Summary};
use crate::error::LabError;
use crate::http::{
    ClassSlotBody, Files, ManifestFields, download, file_name, version_of, version_path,
};
use crate::learning::Classes;
use crate::library::trial::{self, TrialEntry};
use crate::progress::{BatchProgress, Overview, Progress, Published};
use crate::service::{self, VersionFiles};
use crate::store::{AssignmentRow, LabListing, LibrarySourceRow};
use crate::team::{Acting, TeamMember, Teams};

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
    assignments: usize,
    batches: Vec<BatchProgress>,
    team: Vec<TeamMember>,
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
    team: Vec<TeamMember>,
    versions: Vec<VersionBody>,
    assignments: Vec<AssignmentBody>,
    library: Option<LibrarySource>,
    trials: Vec<TrialEntry>,
}

#[derive(Serialize)]
struct LibrarySource {
    id: String,
    version: u32,
    latest_version: u32,
    title: String,
}

fn library_source(row: Option<LibrarySourceRow>) -> Result<Option<LibrarySource>, Problem> {
    row.map(|row| {
        let version = version_of(row.library_version)?;
        Ok(LibrarySource {
            id: row.library_id,
            version,
            latest_version: version_of(row.latest_version)?.max(version),
            title: row.title,
        })
    })
    .transpose()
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

fn published(lab: &LabListing) -> Vec<Published> {
    lab.published_assignments
        .iter()
        .zip(&lab.published_batches)
        .map(|(&assignment, &batch)| Published { assignment, batch })
        .collect()
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    Extension(roster): Extension<Classes>,
    Extension(submissions): Extension<Progress>,
    caller: Caller,
) -> Result<Json<LabList>, Problem> {
    let teams = Teams::load(state.db.pool(), state.clock.now()).await?;
    let listed = service::labs_of(&state, &caller).await?;
    let everything: Vec<Published> = listed.iter().flat_map(published).collect();
    let overview = Overview::load(roster.as_ref(), submissions.as_ref(), &everything).await?;
    let labs = listed
        .into_iter()
        .map(|lab| {
            let published = published(&lab);
            Ok(LabSummary {
                team: teams.of(lab.id),
                id: lab.id,
                slug: lab.slug,
                title: lab.title,
                latest_version: version_of(lab.latest_version)?,
                latest_published: lab.latest_published_at.is_some(),
                assignments: published.len(),
                batches: overview.batches(&published),
            })
        })
        .collect::<Result<_, Problem>>()?;
    Ok(Json(LabList { labs }))
}

pub(crate) async fn create(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Json(body): Json<NewLab>,
) -> Result<(StatusCode, Json<LabCreated>), Problem> {
    let lab = Lab {
        id: LabId::generate(),
        slug: LabSlug::parse(&body.slug).map_err(LabError::from)?,
        title: LabTitle::parse(&body.title).map_err(LabError::from)?,
        summary: Summary::parse(&body.summary).map_err(LabError::from)?,
    };
    let manifest = body.manifest.manifest()?;
    let acting = Acting::of(&caller, &catalogue, &headers);
    service::create_lab(&state, &acting, &lab, &manifest, None).await?;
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
    let detail = service::lab_detail(&state, files.as_ref(), &caller, lab).await?;
    let teams = Teams::load(state.db.pool(), state.clock.now()).await?;
    Ok(Json(LabDetail {
        team: teams.of(detail.lab.id),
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
        library: library_source(detail.library)?,
        trials: trial::lab_entries(&state, detail.lab.id).await?,
    }))
}

pub(crate) async fn start_version(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(lab): Path<LabId>,
) -> Result<(StatusCode, Json<VersionStarted>), Problem> {
    let number = service::start_version(&state, files.as_ref(), &caller, lab).await?;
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
    service::edit_manifest(&state, &caller, lab, number, &manifest).await?;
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
        &caller,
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
    service::remove_file(&state, files.as_ref(), &caller, version, &name).await?;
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
    let bytes = service::read_lab_file(&state, files.as_ref(), &caller, version, &name).await?;
    Ok(download(&name, bytes))
}
