use std::io;
use std::path::Path as FilePath;
use std::sync::Arc;

use axum::Extension;
use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Json, Response};
use serde_json::{Value, json};
use studio_plugin::{Caller, PluginState, Problem, UserId};
use studio_ports::blobs::{BlobError, BlobKey, BlobStore};
use tower_http::services::ServeFile;
use uuid::Uuid;

use crate::Shared;
use crate::error::NotebookError;
use crate::paths::plain_relative_path;
use crate::shelf::{LabCode, LabNotebook};

const CLIENT: &str = include_str!("reva.py");
const CLIENT_NAME: &str = "reva.py";
const FACULTY_ONLY: [&str; 2] = ["checks.py", "solution.ipynb"];
const SETTINGS: &str = "jupyter-lite.json";
const LISTING: &str = "api/contents/all.json";
const NOTEBOOK_TYPE: &str = "application/x-ipynb+json";
const EPOCH: &str = "1970-01-01T00:00:00Z";
const POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self' blob:; img-src 'self' data: blob:; font-src 'self' data:; style-src 'self' 'unsafe-inline'; connect-src 'self'; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'self'";
const MISSING: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Notebook not available</title></head><body><h1>Notebooks that run in your browser are not installed on this server yet</h1><p>Your lab files are safe. Tell your faculty; they can ask the AI Lab administrators to finish the setup.</p></body></html>";

pub(crate) async fn serve(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path((lab, path)): Path<(Uuid, String)>,
    request: Request,
) -> Result<Response, Problem> {
    if !plain_relative_path(&path) {
        return Err(NotebookError::FileNotFound.into());
    }
    let notebook = shared.notebook(lab, state.clock.now()).await?;
    let mut response = match path.as_str() {
        LISTING => Json(listing(
            &file_names(shared.files.as_ref(), &notebook.files).await?,
        ))
        .into_response(),
        SETTINGS => settings(&shared.browser, caller.user(), lab).await?,
        _ => match path.strip_prefix("files/") {
            Some(CLIENT_NAME) => typed(CLIENT_NAME, client(&notebook.code).into_bytes()),
            Some(name) => lab_file(shared.files.as_ref(), &notebook, name).await?,
            None => asset(&shared.browser, &path, request).await?,
        },
    };
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(POLICY),
    );
    Ok(response)
}

pub(crate) async fn is_installed(browser: &FilePath) -> bool {
    tokio::fs::metadata(browser.join(SETTINGS))
        .await
        .is_ok_and(|found| found.is_file())
}

pub(crate) async fn file_names(
    files: &dyn BlobStore,
    folder: &BlobKey,
) -> Result<Vec<String>, NotebookError> {
    let prefix = format!("{folder}/");
    Ok(files
        .list(folder)
        .await?
        .iter()
        .filter_map(|key| key.as_str().strip_prefix(&prefix))
        .filter(|name| !name.contains('/') && *name != CLIENT_NAME && !FACULTY_ONLY.contains(name))
        .map(str::to_owned)
        .collect())
}

fn client(code: &LabCode) -> String {
    CLIENT.replace("{lab_code}", code.as_str())
}

fn listing(names: &[String]) -> Value {
    let content: Vec<Value> = names
        .iter()
        .map(String::as_str)
        .chain([CLIENT_NAME])
        .map(|name| {
            json!({
                "name": name,
                "path": name,
                "type": if is_notebook(name) { "notebook" } else { "file" },
                "mimetype": media_type(name),
                "format": null,
                "content": null,
                "writable": true,
                "size": null,
                "created": EPOCH,
                "last_modified": EPOCH,
            })
        })
        .collect();
    json!({
        "name": "",
        "path": "",
        "type": "directory",
        "mimetype": null,
        "format": "json",
        "content": content,
        "writable": true,
        "size": null,
        "created": EPOCH,
        "last_modified": EPOCH,
    })
}

pub(crate) fn is_notebook(name: &str) -> bool {
    media_type(name) == NOTEBOOK_TYPE
}

fn media_type(name: &str) -> &'static str {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref() {
        Some("ipynb") => NOTEBOOK_TYPE,
        Some("py") => "text/x-python",
        Some("csv") => "text/csv",
        Some("json") => "application/json",
        Some("md") => "text/markdown",
        Some("txt") => "text/plain",
        _ => "application/octet-stream",
    }
}

fn typed(name: &str, bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, media_type(name))], bytes).into_response()
}

async fn lab_file(
    files: &dyn BlobStore,
    notebook: &LabNotebook,
    name: &str,
) -> Result<Response, NotebookError> {
    if name.contains('/') || FACULTY_ONLY.contains(&name) {
        return Err(NotebookError::FileNotFound);
    }
    match files.get(&notebook.files.join(name)?).await {
        Ok(bytes) => Ok(typed(name, bytes)),
        Err(BlobError::NotFound(_)) => Err(NotebookError::FileNotFound),
        Err(error) => Err(error.into()),
    }
}

async fn settings(browser: &FilePath, user: UserId, lab: Uuid) -> Result<Response, NotebookError> {
    let text = match tokio::fs::read_to_string(browser.join(SETTINGS)).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(missing()),
        read => read?,
    };
    let mut config: Value = serde_json::from_str(&text).map_err(io::Error::other)?;
    let data = config
        .as_object_mut()
        .map(|config| {
            config
                .entry("jupyter-config-data")
                .or_insert_with(|| json!({}))
        })
        .and_then(Value::as_object_mut)
        .ok_or_else(|| io::Error::other("jupyter-lite.json is not a settings object"))?;
    data.insert(
        "contentsStorageName".to_owned(),
        json!(format!("reva-{}-{lab}", user.as_uuid())),
    );
    data.insert("exposeAppInBrowser".to_owned(), json!(true));
    Ok(Json(config).into_response())
}

async fn asset(
    browser: &FilePath,
    path: &str,
    request: Request,
) -> Result<Response, NotebookError> {
    if !is_installed(browser).await {
        return Ok(missing());
    }
    let served = ServeFile::new(browser.join(path)).try_call(request).await?;
    Ok(served.map(Body::new))
}

fn missing() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, Html(MISSING)).into_response()
}
