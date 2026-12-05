use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, Catalogue, PluginState, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::LabId;
use crate::http::Files;
use crate::library::history::{self, Edit, Event, EventKind, FileChange, Line};
use crate::library::manifest::{LibraryManifest, Status, Track};
use crate::library::notebook::Notebook;
use crate::library::service::{
    self, Choice, Comparison, Filters, LibraryError, Upload, UploadReport, Uploaded, version_number,
};
use crate::library::store::VersionRow;
use crate::team::Acting;

pub(crate) struct Failure(LibraryError);

impl From<LibraryError> for Failure {
    fn from(error: LibraryError) -> Self {
        Self(error)
    }
}

#[derive(Serialize)]
struct ProblemBody {
    lab: Option<String>,
    message: String,
}

#[derive(Serialize)]
struct Refused {
    code: &'static str,
    message: String,
    problems: Vec<ProblemBody>,
}

fn refused(problems: Vec<crate::library::bundle::Problem>, edit: bool) -> Response {
    let one = problems.len() == 1;
    let (start, end) = if edit {
        ("The change was not saved: the lab has", "save again")
    } else {
        (
            "Nothing was added to the library: the bundle has",
            "upload the bundle again",
        )
    };
    let message = format!(
        "{start} {} {}. Fix {} and {end}.",
        problems.len(),
        if one { "problem" } else { "problems" },
        if one { "it" } else { "them" },
    );
    let body = Refused {
        code: if edit {
            "library_lab_invalid"
        } else {
            "bundle_invalid"
        },
        message,
        problems: problems
            .into_iter()
            .map(|problem| ProblemBody {
                lab: problem.lab,
                message: problem.message,
            })
            .collect(),
    };
    (StatusCode::UNPROCESSABLE_ENTITY, Json(body)).into_response()
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let message = self.0.to_string();
        let problem = match self.0 {
            LibraryError::Refused(problems) => return refused(problems, false),
            LibraryError::EditRefused(problems) => return refused(problems, true),
            LibraryError::CannotEdit => {
                Problem::new(StatusCode::FORBIDDEN, "cannot_edit_library_labs", message)
            }
            LibraryError::Moved(_) => {
                Problem::new(StatusCode::CONFLICT, "library_lab_moved", message)
            }
            LibraryError::NothingChanged => Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "library_lab_unchanged",
                message,
            ),
            LibraryError::NotFound => {
                Problem::new(StatusCode::NOT_FOUND, "library_lab_not_found", message)
            }
            LibraryError::TrialNotFound => {
                Problem::new(StatusCode::NOT_FOUND, "trial_not_found", message)
            }
            LibraryError::Planned(_) => {
                Problem::new(StatusCode::CONFLICT, "library_lab_planned", message)
            }
            LibraryError::CannotCreate => {
                Problem::new(StatusCode::FORBIDDEN, "cannot_create_labs", message)
            }
            LibraryError::Lab(error) => Problem::from(error),
        };
        problem.into_response()
    }
}

#[derive(Serialize)]
pub(crate) struct LibraryList {
    labs: Vec<SummaryBody>,
    facets: FacetsBody,
}

#[derive(Serialize)]
struct SummaryBody {
    id: String,
    version: u32,
    status: Status,
    hidden: bool,
    title: String,
    track: Track,
    domain: String,
    modality: String,
    year: u32,
    level: String,
    time: String,
    courses: Vec<String>,
    program: String,
    objective: String,
    has_checks: bool,
}

#[derive(Serialize)]
struct FacetsBody {
    courses: Vec<String>,
    years: Vec<u32>,
    tracks: Vec<Track>,
    domains: Vec<String>,
    levels: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct VersionBody {
    id: String,
    version: u32,
    versions: Vec<u32>,
    latest_version: u32,
    hidden: bool,
    manifest: LibraryManifest,
    starter: Option<Notebook>,
    has_solution: bool,
    has_checks: bool,
    #[serde(with = "time::serde::rfc3339")]
    uploaded_at: OffsetDateTime,
}

#[derive(Deserialize)]
pub(crate) struct UseBody {
    slug: String,
    title: String,
}

#[derive(Serialize)]
pub(crate) struct Created {
    id: LabId,
}

#[derive(Deserialize)]
pub(crate) struct Between {
    from: u32,
    to: u32,
}

#[derive(Serialize)]
struct ChangeBody {
    field: &'static str,
    before: String,
    after: String,
}

#[derive(Serialize)]
pub(crate) struct ComparisonBody {
    id: String,
    title: String,
    from: u32,
    to: u32,
    changes: Vec<ChangeBody>,
    starter_changed: bool,
    solution_changed: bool,
    checks_changed: bool,
}

#[derive(Deserialize)]
pub(crate) struct Hidden {
    hidden: bool,
}

#[derive(Deserialize)]
pub(crate) struct BundleName {
    name: Option<String>,
}

#[derive(Serialize)]
struct UploadedBody {
    id: String,
    version: u32,
    title: String,
    status: Status,
}

#[derive(Serialize)]
pub(crate) struct ReportBody {
    id: Uuid,
    file_name: String,
    added: Vec<UploadedBody>,
    unchanged: Vec<UploadedBody>,
}

#[derive(Serialize)]
struct UploadBody {
    id: Uuid,
    file_name: String,
    uploaded_by: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    uploaded_at: OffsetDateTime,
    added: u32,
    unchanged: u32,
}

#[derive(Serialize)]
pub(crate) struct UploadsBody {
    uploads: Vec<UploadBody>,
}

fn summary(row: VersionRow) -> Result<SummaryBody, LibraryError> {
    let manifest = row.manifest.0;
    Ok(SummaryBody {
        id: row.library_id,
        version: version_number(row.version)?,
        status: row.status,
        hidden: row.hidden,
        title: manifest.title,
        track: manifest.track,
        domain: manifest.domain,
        modality: manifest.modality,
        year: manifest.year,
        level: manifest.level,
        time: manifest.time,
        courses: manifest.courses,
        program: manifest.program,
        objective: manifest.objective,
        has_checks: row.checks_sha256.is_some(),
    })
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    caller: Caller,
    Query(filters): Query<Filters>,
) -> Result<Json<LibraryList>, Failure> {
    let listing = service::list(&state, &caller, &filters).await?;
    let facets = listing.facets;
    Ok(Json(LibraryList {
        labs: listing
            .labs
            .into_iter()
            .map(summary)
            .collect::<Result<_, _>>()?,
        facets: FacetsBody {
            courses: facets.courses.into_iter().collect(),
            years: facets.years.into_iter().collect(),
            tracks: facets.tracks.into_iter().collect(),
            domains: facets.domains.into_iter().collect(),
            levels: facets.levels.into_iter().collect(),
        },
    }))
}

pub(crate) async fn preview(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path((id, version)): Path<(String, u32)>,
) -> Result<Json<VersionBody>, Failure> {
    let preview = service::preview(&state, files.as_ref(), &caller, &id, version).await?;
    let versions = preview
        .versions
        .iter()
        .map(|&version| version_number(version))
        .collect::<Result<Vec<_>, _>>()?;
    let row = preview.row;
    Ok(Json(VersionBody {
        id: row.library_id,
        version: version_number(row.version)?,
        latest_version: versions.iter().copied().max().unwrap_or(version),
        versions,
        hidden: row.hidden,
        manifest: row.manifest.0,
        starter: preview.starter,
        has_solution: row.solution_sha256.is_some(),
        has_checks: row.checks_sha256.is_some(),
        uploaded_at: row.created_at,
    }))
}

pub(crate) async fn use_lab(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Path((id, version)): Path<(String, u32)>,
    Json(body): Json<UseBody>,
) -> Result<(StatusCode, Json<Created>), Failure> {
    let acting = Acting::of(&caller, &catalogue, &headers);
    let choice = Choice {
        id: &id,
        version,
        slug: &body.slug,
        title: &body.title,
    };
    let lab = service::use_lab(&state, files.as_ref(), &acting, &choice).await?;
    Ok((StatusCode::CREATED, Json(Created { id: lab })))
}

pub(crate) async fn compare(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<String>,
    Query(between): Query<Between>,
) -> Result<Json<ComparisonBody>, Failure> {
    let Comparison {
        title,
        changes,
        starter_changed,
        solution_changed,
        checks_changed,
    } = service::compare(&state, &caller, &id, (between.from, between.to)).await?;
    Ok(Json(ComparisonBody {
        id,
        title,
        from: between.from,
        to: between.to,
        changes: changes
            .into_iter()
            .map(|change| ChangeBody {
                field: change.field,
                before: change.before,
                after: change.after,
            })
            .collect(),
        starter_changed,
        solution_changed,
        checks_changed,
    }))
}

pub(crate) async fn hide(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<String>,
    Json(body): Json<Hidden>,
) -> Result<StatusCode, Failure> {
    service::hide(&state, &caller, &id, body.hidden).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn uploaded_body(lab: Uploaded) -> UploadedBody {
    UploadedBody {
        id: lab.id,
        version: lab.version,
        title: lab.title,
        status: lab.status,
    }
}

pub(crate) async fn upload(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Query(name): Query<BundleName>,
    body: Bytes,
) -> Result<(StatusCode, Json<ReportBody>), Failure> {
    let UploadReport {
        id,
        file_name,
        added,
        unchanged,
    } = service::upload(&state, files.as_ref(), &caller, name.name.as_deref(), &body).await?;
    tracing::info!(
        upload = %id,
        added = added.len(),
        unchanged = unchanged.len(),
        "a lab library bundle was uploaded"
    );
    Ok((
        StatusCode::CREATED,
        Json(ReportBody {
            id,
            file_name,
            added: added.into_iter().map(uploaded_body).collect(),
            unchanged: unchanged.into_iter().map(uploaded_body).collect(),
        }),
    ))
}

fn upload_body(Upload { row, uploaded_by }: Upload) -> UploadBody {
    UploadBody {
        id: row.id,
        file_name: row.file_name,
        uploaded_by,
        uploaded_at: row.created_at,
        added: u32::try_from(row.added).unwrap_or_default(),
        unchanged: u32::try_from(row.unchanged).unwrap_or_default(),
    }
}

pub(crate) async fn uploads(
    State(state): State<PluginState>,
) -> Result<Json<UploadsBody>, Failure> {
    Ok(Json(UploadsBody {
        uploads: service::uploads(&state)
            .await?
            .into_iter()
            .map(upload_body)
            .collect(),
    }))
}

#[derive(Deserialize)]
pub(crate) struct EditBody {
    base_version: u32,
    manifest: LibraryManifest,
    starter: Option<String>,
    solution: Option<String>,
    checks: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Saved {
    id: String,
    version: u32,
}

pub(crate) async fn edit(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(id): Path<String>,
    Json(body): Json<EditBody>,
) -> Result<(StatusCode, Json<Saved>), Failure> {
    let version = history::edit(
        &state,
        files.as_ref(),
        &caller,
        &id,
        Edit {
            base_version: body.base_version,
            manifest: body.manifest,
            starter: body.starter,
            solution: body.solution,
            checks: body.checks,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(Saved { id, version })))
}

pub(crate) async fn restore(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path((id, version)): Path<(String, u32)>,
) -> Result<(StatusCode, Json<Saved>), Failure> {
    let version = history::restore(&state, files.as_ref(), &caller, &id, version).await?;
    Ok((StatusCode::CREATED, Json(Saved { id, version })))
}

#[derive(Serialize)]
struct PersonBody {
    name: String,
    roles: Vec<String>,
}

#[derive(Serialize)]
struct FileBody {
    name: &'static str,
    change: FileChange,
    diff: Option<Vec<Line>>,
}

#[derive(Serialize)]
struct EventBody {
    kind: EventKind,
    version: Option<u32>,
    restored_from: Option<u32>,
    file_name: Option<String>,
    by: Option<PersonBody>,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
    changes: Vec<ChangeBody>,
    files: Vec<FileBody>,
}

#[derive(Serialize)]
pub(crate) struct HistoryBody {
    id: String,
    can_edit: bool,
    events: Vec<EventBody>,
}

fn event_body(event: Event) -> EventBody {
    EventBody {
        kind: event.kind,
        version: event.version,
        restored_from: event.restored_from,
        file_name: event.file_name,
        by: event.by.map(|person| PersonBody {
            name: person.name,
            roles: person.roles,
        }),
        at: event.at,
        changes: event
            .changes
            .into_iter()
            .map(|change| ChangeBody {
                field: change.field,
                before: change.before,
                after: change.after,
            })
            .collect(),
        files: event
            .files
            .into_iter()
            .map(|file| FileBody {
                name: file.name,
                change: file.change,
                diff: file.diff,
            })
            .collect(),
    }
}

pub(crate) async fn history(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Json<HistoryBody>, Failure> {
    let events = history::history(&state, files.as_ref(), &caller, &id).await?;
    Ok(Json(HistoryBody {
        id,
        can_edit: history::may_edit(&caller),
        events: events.into_iter().map(event_body).collect(),
    }))
}
