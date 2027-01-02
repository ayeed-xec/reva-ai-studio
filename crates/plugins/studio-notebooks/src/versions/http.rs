use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem, Scope, UserId};
use studio_ports::blobs::BlobKey;
use studio_ports::roster::{BatchId, PersonId};
use time::OffsetDateTime;
use uuid::Uuid;

use super::diff::{CellChange, compare as compare_cells};
use super::view::{Cell, cells};
use super::{
    KEEP, Kind, MAX_BYTES, Owner, Snapshot, Version, keep_if_changed, keep_while_working, put_back,
    store, working_copy,
};
use crate::error::NotebookError;
use crate::{Shared, VIEW_STUDENT_VERSIONS};

#[derive(Serialize)]
pub struct NotebookVersion {
    id: Uuid,
    kind: Kind,
    automatic: bool,
    note: String,
    file_name: String,
    bytes: u32,
    #[serde(with = "time::serde::rfc3339")]
    saved_at: OffsetDateTime,
}

impl From<&Version> for NotebookVersion {
    fn from(version: &Version) -> Self {
        Self {
            id: version.id,
            kind: version.kind,
            automatic: version.automatic(),
            note: version.note.clone(),
            file_name: version.file_name.clone(),
            bytes: u32::try_from(version.bytes).unwrap_or_default(),
            saved_at: version.created_at,
        }
    }
}

#[derive(Serialize)]
pub struct VersionList {
    lab_title: String,
    student_name: Option<String>,
    keeps: u32,
    largest_bytes: u32,
    versions: Vec<NotebookVersion>,
}

#[derive(Serialize)]
pub struct VersionPage {
    lab_title: String,
    student_name: Option<String>,
    version: NotebookVersion,
    cells: Vec<Cell>,
}

#[derive(Serialize)]
pub struct VersionComparison {
    lab_title: String,
    older: NotebookVersion,
    newer: NotebookVersion,
    cells: Vec<CellChange>,
}

#[derive(Serialize)]
pub struct Restored {
    version: NotebookVersion,
    saved_current: Option<NotebookVersion>,
    file_name: String,
    notebook: Option<String>,
}

#[derive(Deserialize)]
pub struct SaveVersion {
    #[serde(default)]
    note: String,
    #[serde(default)]
    notebook: Option<String>,
    #[serde(default)]
    automatic: bool,
}

#[derive(Deserialize)]
pub struct RestoreVersion {
    #[serde(default)]
    notebook: Option<String>,
}

#[derive(Deserialize)]
pub struct Compared {
    older: Uuid,
    newer: Uuid,
}

fn owner(student: UserId, lab: Uuid) -> Owner {
    Owner { student, lab }
}

fn listed(
    lab_title: String,
    student_name: Option<String>,
    versions: &[Version],
) -> Json<VersionList> {
    Json(VersionList {
        lab_title,
        student_name,
        keeps: u32::try_from(KEEP).unwrap_or(u32::MAX),
        largest_bytes: u32::try_from(MAX_BYTES).unwrap_or(u32::MAX),
        versions: versions.iter().map(NotebookVersion::from).collect(),
    })
}

async fn found(state: &PluginState, owner: Owner, version: Uuid) -> Result<Version, NotebookError> {
    store::find(state.db.pool(), owner, version)
        .await?
        .ok_or(NotebookError::VersionNotFound)
}

async fn text_of(shared: &Shared, version: &Version) -> Result<String, NotebookError> {
    let bytes = shared.files.get(&BlobKey::new(&version.blob_key)?).await?;
    String::from_utf8(bytes).map_err(|_| NotebookError::NotANotebook)
}

async fn page(
    shared: &Shared,
    state: &PluginState,
    owner: Owner,
    version: Uuid,
    student_name: Option<String>,
) -> Result<VersionPage, NotebookError> {
    let notebook = shared
        .notebook_of(owner.student.as_uuid(), owner.lab, state.clock.now())
        .await?;
    let version = found(state, owner, version).await?;
    let cells = cells(&text_of(shared, &version).await?)?;
    Ok(VersionPage {
        lab_title: notebook.title,
        student_name,
        version: NotebookVersion::from(&version),
        cells,
    })
}

#[derive(Serialize)]
pub struct MyNotebook {
    lab_id: Uuid,
    lab_title: Option<String>,
    versions: u32,
    #[serde(with = "time::serde::rfc3339")]
    saved_at: OffsetDateTime,
    latest_version: Uuid,
    previous_version: Option<Uuid>,
}

#[derive(Serialize)]
pub struct MyNotebooks {
    notebooks: Vec<MyNotebook>,
}

pub(crate) async fn mine(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<MyNotebooks>, Problem> {
    let kept = store::kept_by(state.db.pool(), caller.user().as_uuid())
        .await
        .map_err(NotebookError::from)?;
    let now = state.clock.now();
    let mut notebooks = Vec::with_capacity(kept.len());
    for row in kept {
        let lab_title = shared
            .notebook(row.lab, now)
            .await
            .ok()
            .map(|lab| lab.title);
        notebooks.push(MyNotebook {
            lab_id: row.lab,
            lab_title,
            versions: u32::try_from(row.versions).unwrap_or(u32::MAX),
            saved_at: row.saved_at,
            latest_version: row.latest,
            previous_version: row.previous,
        });
    }
    Ok(Json(MyNotebooks { notebooks }))
}

pub(crate) async fn list(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
) -> Result<Json<VersionList>, Problem> {
    let notebook = shared
        .notebook_of(caller.user().as_uuid(), lab, state.clock.now())
        .await?;
    let versions = store::list(state.db.pool(), owner(caller.user(), lab))
        .await
        .map_err(NotebookError::from)?;
    Ok(listed(notebook.title, None, &versions))
}

pub(crate) async fn save(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
    Json(body): Json<SaveVersion>,
) -> Result<(StatusCode, Json<NotebookVersion>), Problem> {
    let notebook = shared
        .notebook_of(caller.user().as_uuid(), lab, state.clock.now())
        .await?;
    let working = working_copy(&shared, &caller, &notebook, body.notebook).await?;
    let (version, stored) = keep_while_working(
        &state,
        shared.files.as_ref(),
        owner(caller.user(), lab),
        Snapshot {
            kind: Kind::Manual,
            autosave: body.automatic,
            note: &body.note,
            file_name: &working.file_name,
            text: working.text,
        },
    )
    .await?;
    let status = if stored {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(NotebookVersion::from(&version))))
}

pub(crate) async fn view(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path((lab, version)): Path<(Uuid, Uuid)>,
) -> Result<Json<VersionPage>, Problem> {
    Ok(Json(
        page(&shared, &state, owner(caller.user(), lab), version, None).await?,
    ))
}

pub(crate) async fn compare(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
    Query(pair): Query<Compared>,
) -> Result<Json<VersionComparison>, Problem> {
    let notebook = shared
        .notebook_of(caller.user().as_uuid(), lab, state.clock.now())
        .await?;
    let owner = owner(caller.user(), lab);
    let older = found(&state, owner, pair.older).await?;
    let newer = found(&state, owner, pair.newer).await?;
    let before = cells(&text_of(&shared, &older).await?)?;
    let after = cells(&text_of(&shared, &newer).await?)?;
    Ok(Json(VersionComparison {
        lab_title: notebook.title,
        older: NotebookVersion::from(&older),
        newer: NotebookVersion::from(&newer),
        cells: compare_cells(&before, &after),
    }))
}

pub(crate) async fn restore(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path((lab, version)): Path<(Uuid, Uuid)>,
    Json(body): Json<RestoreVersion>,
) -> Result<Json<Restored>, Problem> {
    let notebook = shared
        .notebook_of(caller.user().as_uuid(), lab, state.clock.now())
        .await?;
    let owner = owner(caller.user(), lab);
    let chosen = found(&state, owner, version).await?;
    let text = text_of(&shared, &chosen).await?;
    let current = match working_copy(&shared, &caller, &notebook, body.notebook).await {
        Ok(current) => Some(current),
        Err(NotebookError::WorkingFileMissing) => None,
        Err(error) => return Err(error.into()),
    };
    let file_name = shared.notebook_file(&notebook).await?;
    let saved_current = match current {
        Some(current) => {
            keep_if_changed(
                &state,
                shared.files.as_ref(),
                owner,
                Snapshot {
                    kind: Kind::BeforeRestore,
                    autosave: false,
                    note: "",
                    file_name: &current.file_name,
                    text: current.text,
                },
            )
            .await?
        }
        None => None,
    };
    let on_server = put_back(&shared, &caller, &notebook, &file_name, &text).await?;
    Ok(Json(Restored {
        version: NotebookVersion::from(&chosen),
        saved_current: saved_current.as_ref().map(NotebookVersion::from),
        file_name,
        notebook: if on_server { None } else { Some(text) },
    }))
}

async fn taught_student(
    shared: &Shared,
    caller: &Caller,
    lab: Uuid,
    student: Uuid,
) -> Result<Option<String>, NotebookError> {
    let taking = shared.shelf.batches_taking(lab).await?;
    let person = PersonId::from_uuid(student);
    let taught = shared
        .roster
        .batches_of(person)
        .await?
        .into_iter()
        .find(|batch| {
            taking.contains(&batch.as_uuid())
                && caller.holds_on(VIEW_STUDENT_VERSIONS, Scope::Batch(batch.as_uuid()))
        })
        .ok_or(NotebookError::NotYourStudent)?;
    named(shared, taught, person).await
}

async fn named(
    shared: &Shared,
    batch: BatchId,
    person: PersonId,
) -> Result<Option<String>, NotebookError> {
    Ok(shared
        .roster
        .students_of(batch)
        .await?
        .into_iter()
        .find(|entry| entry.person == Some(person))
        .map(|entry| entry.display_name))
}

pub(crate) async fn student_list(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path((lab, student)): Path<(Uuid, Uuid)>,
) -> Result<Json<VersionList>, Problem> {
    let notebook = shared.notebook_of(student, lab, state.clock.now()).await?;
    let name = taught_student(&shared, &caller, lab, student).await?;
    let versions = store::list(state.db.pool(), owner(UserId::from_uuid(student), lab))
        .await
        .map_err(NotebookError::from)?;
    Ok(listed(notebook.title, name, &versions))
}

pub(crate) async fn student_view(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path((lab, student, version)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<Json<VersionPage>, Problem> {
    let name = taught_student(&shared, &caller, lab, student).await?;
    Ok(Json(
        page(
            &shared,
            &state,
            owner(UserId::from_uuid(student), lab),
            version,
            name,
        )
        .await?,
    ))
}
#[derive(Serialize)]
pub(crate) struct Solution {
    notebook: String,
}

pub(crate) async fn solution(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
) -> Result<Json<Solution>, Problem> {
    let notebook = shared.notebook(lab, state.clock.now()).await?;
    let taking = shared
        .shelf
        .batches_taking(lab)
        .await
        .map_err(NotebookError::from)?;
    let teaches = caller.holds(VIEW_STUDENT_VERSIONS)
        || taking
            .iter()
            .any(|&batch| caller.holds_on(VIEW_STUDENT_VERSIONS, Scope::Batch(batch)));
    if !teaches {
        return Err(NotebookError::FileNotFound.into());
    }
    let bytes = match shared
        .files
        .get(
            &notebook
                .files
                .join(SOLUTION_FILE)
                .map_err(NotebookError::from)?,
        )
        .await
    {
        Ok(bytes) => bytes,
        Err(studio_ports::blobs::BlobError::NotFound(_)) => {
            return Err(NotebookError::FileNotFound.into());
        }
        Err(error) => return Err(NotebookError::from(error).into()),
    };
    Ok(Json(Solution {
        notebook: String::from_utf8(bytes).map_err(|_| NotebookError::FileNotFound)?,
    }))
}

const SOLUTION_FILE: &str = "solution.ipynb";
