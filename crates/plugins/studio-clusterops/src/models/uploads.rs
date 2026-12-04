use std::collections::BTreeSet;
use std::io;
use std::path::{Path as FilePath, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use studio_plugin::{Caller, PluginState};
use time::OffsetDateTime;
use tokio::fs::{self, OpenOptions};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use super::actions::{not_a_folder, valid_folder};
use super::check::{self, Contents, ModelCheck};
use super::store::{self, CopyRow, CopyState, UploadRow};
use crate::actions::Refusal;
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::service::{Names, Person};

const GIB: u64 = 1_073_741_824;
const MOST_FILES: usize = 2_000;
const DEEPEST: usize = 12;
const LONGEST_PART: usize = 200;
const LARGEST_REQUEST: u64 = 64 * 1_048_576;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct PlannedFile {
    pub(crate) path: String,
    pub(crate) bytes: u64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NewUpload {
    folder: String,
    files: Vec<PlannedFile>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Part {
    path: String,
    offset: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct PartReceived {
    received: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct FileView {
    path: String,
    bytes: u64,
    received: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct CopyView {
    server: String,
    state: CopyState,
    sent_bytes: u64,
    note: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct UploadView {
    id: Uuid,
    folder: String,
    total_bytes: u64,
    received_bytes: u64,
    complete: bool,
    files: Vec<FileView>,
    check: Option<ModelCheck>,
    copies: Vec<CopyView>,
    by: Person,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub(crate) struct UploadList {
    enabled: bool,
    largest_bytes: u64,
    uploads: Vec<UploadView>,
}

pub(crate) struct Staged {
    pub(crate) folder: String,
    pub(crate) files: Vec<PlannedFile>,
    pub(crate) total_bytes: u64,
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<UploadList>, ConsoleFailure> {
    let names = Names::load(&state).await?;
    let mut uploads = Vec::new();
    if let Some(root) = &console.serving.upload_dir {
        for row in store::uploads(state.db.pool()).await? {
            let copies = store::copies_of(state.db.pool(), row.id).await?;
            uploads.push(view(root, row, copies, &names).await?);
        }
    }
    Ok(Json(UploadList {
        enabled: console.serving.upload_dir.is_some(),
        largest_bytes: largest(&console),
        uploads,
    }))
}

pub(crate) async fn start(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
    caller: Caller,
    Json(request): Json<NewUpload>,
) -> Result<(StatusCode, Json<UploadView>), ConsoleFailure> {
    let root = staging(&console)?;
    let folder = request.folder.trim().to_owned();
    if !valid_folder(&folder) {
        return Err(not_a_folder(&folder).into());
    }
    let files = planned(request.files, largest(&console))?;
    let total: u64 = files.iter().map(|file| file.bytes).sum();
    let top: Vec<&str> = files
        .iter()
        .map(|file| file.path.as_str())
        .filter(|path| !path.contains('/'))
        .collect();
    let missing = check::file_problems(&top, top.contains(&"config.json"));
    if !missing.is_empty() {
        return Err(Refusal::Invalid(format!(
            "The folder you picked cannot be served yet. {}",
            missing.join(" ")
        ))
        .into());
    }
    let id = Uuid::now_v7();
    let row = UploadRow {
        id,
        folder,
        files: serde_json::to_value(&files).map_err(|error| {
            ConsoleFailure::Missing(format!("The file list could not be kept: {error}."))
        })?,
        total_bytes: signed(total),
        created_by: caller.user().as_uuid(),
        created_at: state.clock.now(),
    };
    fs::create_dir_all(root.join(id.to_string())).await?;
    store::insert_upload(state.db.pool(), &row).await?;
    let names = Names::load(&state).await?;
    Ok((
        StatusCode::CREATED,
        Json(view(root, row, Vec::new(), &names).await?),
    ))
}

pub(crate) async fn part(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
    Path(id): Path<Uuid>,
    Query(part): Query<Part>,
    body: Body,
) -> Result<Json<PartReceived>, ConsoleFailure> {
    let root = staging(&console)?;
    let row = store::upload(state.db.pool(), id).await?.ok_or_else(gone)?;
    let files = files_of(&row);
    let planned = files
        .iter()
        .find(|file| file.path == part.path)
        .ok_or_else(|| {
            Refusal::Invalid(format!(
                "{} is not one of the files of this upload. Start the upload again.",
                part.path
            ))
        })?;
    let target = root.join(id.to_string()).join(&planned.path);
    let _writing = console.uploading.lock().await;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).await?;
    }
    let received = size_of(&target).await?;
    if received != part.offset {
        return Err(Refusal::OutOfStep(format!(
            "The studio has {received} bytes of {} and expected the next part from there. The page resumes from that point.",
            planned.path
        ))
        .into());
    }
    let allowance = planned.bytes.saturating_sub(received).min(LARGEST_REQUEST);
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&target)
        .await?;
    let mut stream = body.into_data_stream();
    let mut written: u64 = 0;
    let mut broken = None;
    while let Some(chunk) = stream.next().await {
        let Ok(bytes) = chunk else {
            break;
        };
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if written.saturating_add(length) > allowance {
            broken = Some(Refusal::Invalid(format!(
                "More data arrived for {} than its size of {} bytes. Pick the folder again and restart the upload.",
                planned.path, planned.bytes
            )));
            break;
        }
        file.write_all(&bytes).await?;
        written = written.saturating_add(length);
    }
    file.flush().await?;
    file.sync_data().await?;
    drop(file);
    store::touch_upload(state.db.pool(), id, state.clock.now()).await?;
    if let Some(refusal) = broken {
        return Err(refusal.into());
    }
    Ok(Json(PartReceived {
        received: received.saturating_add(written),
    }))
}

pub(crate) async fn discard(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ConsoleFailure> {
    let root = staging(&console)?;
    let copies = store::copies_of(state.db.pool(), id).await?;
    if copies
        .iter()
        .any(|copy| matches!(copy.state, CopyState::Waiting | CopyState::Sending))
    {
        return Err(Refusal::NotAllowed(
            "This upload is still being copied to a server. Wait until the copy is done or has failed, then discard it."
                .to_owned(),
        )
        .into());
    }
    if !store::delete_upload(state.db.pool(), id).await? {
        return Err(gone());
    }
    remove_tree(&root.join(id.to_string())).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn ready(
    state: &PluginState,
    console: &Console,
    id: Uuid,
) -> Result<Staged, ConsoleFailure> {
    let root = staging(console)?;
    let row = store::upload(state.db.pool(), id).await?.ok_or_else(gone)?;
    let files = files_of(&row);
    let folder = root.join(id.to_string());
    let mut waiting = Vec::new();
    for file in &files {
        if size_of(&folder.join(&file.path)).await? != file.bytes {
            waiting.push(file.path.clone());
        }
    }
    if !waiting.is_empty() {
        return Err(Refusal::NotAllowed(format!(
            "{} of the {} files have not fully arrived yet ({}). Finish the upload first; the page resumes it where it stopped.",
            waiting.len(),
            files.len(),
            waiting.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
        ))
        .into());
    }
    let check = inspect(&folder, &files, unsigned(row.total_bytes)).await?;
    if !check.ready {
        return Err(Refusal::NotAllowed(format!(
            "The model is not ready to serve: {}",
            check.problems.join(" ")
        ))
        .into());
    }
    Ok(Staged {
        folder: row.folder,
        total_bytes: unsigned(row.total_bytes),
        files,
    })
}

pub(crate) fn staged_file(console: &Console, upload: Uuid, path: &str) -> Option<PathBuf> {
    console
        .serving
        .upload_dir
        .as_ref()
        .map(|root| root.join(upload.to_string()).join(path))
}

pub(crate) fn files_of(row: &UploadRow) -> Vec<PlannedFile> {
    serde_json::from_value(row.files.clone()).unwrap_or_default()
}

pub(crate) fn unsigned(bytes: i64) -> u64 {
    u64::try_from(bytes).unwrap_or(0)
}

pub(crate) fn signed(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

fn gone() -> ConsoleFailure {
    ConsoleFailure::Missing(
        "This upload no longer exists. It may have been discarded; start it again.".to_owned(),
    )
}

fn largest(console: &Console) -> u64 {
    u64::from(console.serving.max_upload_gib).saturating_mul(GIB)
}

fn staging(console: &Console) -> Result<&PathBuf, ConsoleFailure> {
    console.serving.upload_dir.as_ref().ok_or_else(|| {
        Refusal::NotAllowed(
            "Uploading models is not set up on this studio. Set upload_dir under [clusterops.serving] to a folder with room for the largest model, then restart the studio."
                .to_owned(),
        )
        .into()
    })
}

fn planned(files: Vec<PlannedFile>, largest: u64) -> Result<Vec<PlannedFile>, Refusal> {
    if files.is_empty() || files.len() > MOST_FILES {
        return Err(Refusal::Invalid(format!(
            "Pick a model folder with between 1 and {MOST_FILES} files."
        )));
    }
    let mut seen = BTreeSet::new();
    let mut total: u64 = 0;
    for file in &files {
        if !safe_path(&file.path) {
            return Err(Refusal::Invalid(format!(
                "{} is not a usable file name. Leave out hidden files and names with a backslash or colon.",
                file.path
            )));
        }
        if !seen.insert(file.path.as_str()) {
            return Err(Refusal::Invalid(format!("{} is listed twice.", file.path)));
        }
        total = total.saturating_add(file.bytes);
    }
    if total > largest {
        return Err(Refusal::Invalid(format!(
            "The folder holds {} GB, more than the {} GB an upload may hold. Raise max_upload_gib under [clusterops.serving] if the staging folder has room.",
            check::gigabytes(total),
            check::gigabytes(largest)
        )));
    }
    Ok(files)
}

pub(crate) fn safe_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() <= DEEPEST
        && parts.iter().all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part.chars().count() <= LONGEST_PART
                && !part
                    .chars()
                    .any(|letter| letter.is_control() || matches!(letter, '\\' | ':'))
        })
}

async fn size_of(file: &FilePath) -> Result<u64, io::Error> {
    match fs::metadata(file).await {
        Ok(found) => Ok(found.len()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}

async fn remove_tree(folder: &FilePath) -> Result<(), io::Error> {
    match fs::remove_dir_all(folder).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

async fn inspect(
    folder: &FilePath,
    files: &[PlannedFile],
    total: u64,
) -> Result<ModelCheck, io::Error> {
    let config_file = folder.join("config.json");
    let config: Option<Value> = if size_of(&config_file).await? <= check::largest_config() {
        fs::read(&config_file)
            .await
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    } else {
        None
    };
    let top: Vec<&str> = files
        .iter()
        .map(|file| file.path.as_str())
        .filter(|path| !path.contains('/'))
        .collect();
    Ok(check::inspect(&Contents {
        config: config.as_ref(),
        files: top,
        size_bytes: total,
    }))
}

async fn view(
    root: &FilePath,
    row: UploadRow,
    copies: Vec<CopyRow>,
    names: &Names,
) -> Result<UploadView, ConsoleFailure> {
    let folder = root.join(row.id.to_string());
    let planned = files_of(&row);
    let mut files = Vec::with_capacity(planned.len());
    for file in planned {
        let received = size_of(&folder.join(&file.path)).await?.min(file.bytes);
        files.push(FileView {
            received,
            path: file.path,
            bytes: file.bytes,
        });
    }
    let total = unsigned(row.total_bytes);
    let received: u64 = files.iter().map(|file| file.received).sum();
    let complete = files.iter().all(|file| file.received == file.bytes);
    let check = if complete {
        let planned: Vec<PlannedFile> = files
            .iter()
            .map(|file| PlannedFile {
                path: file.path.clone(),
                bytes: file.bytes,
            })
            .collect();
        Some(inspect(&folder, &planned, total).await?)
    } else {
        None
    };
    Ok(UploadView {
        id: row.id,
        folder: row.folder,
        total_bytes: total,
        received_bytes: received,
        complete,
        files,
        check,
        copies: copies
            .into_iter()
            .map(|copy| CopyView {
                server: copy.server,
                state: copy.state,
                sent_bytes: unsigned(copy.sent_bytes),
                note: copy.note,
            })
            .collect(),
        by: names.person(row.created_by),
        at: row.created_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_hidden_files_parent_folders_and_repeats() {
        assert!(safe_path("config.json"));
        assert!(safe_path("onnx/model.onnx"));
        assert!(!safe_path(".gitattributes"));
        assert!(!safe_path("../config.json"));
        assert!(!safe_path("a//b"));
        assert!(!safe_path("c:/x"));
        let twice = vec![
            PlannedFile {
                path: "config.json".to_owned(),
                bytes: 1,
            },
            PlannedFile {
                path: "config.json".to_owned(),
                bytes: 1,
            },
        ];
        assert!(planned(twice, GIB).is_err());
        let large = vec![PlannedFile {
            path: "model.safetensors".to_owned(),
            bytes: 2 * GIB,
        }];
        assert!(planned(large, GIB).is_err());
    }
}
