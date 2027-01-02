use std::collections::BTreeMap;
use std::io;
use std::path::Path as FilePath;
use std::sync::Arc;

use axum::Extension;
use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Json, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use studio_plugin::{Caller, PluginState, PolicyField, Problem, UserId};
use studio_ports::blobs::{BlobError, BlobKey, BlobStore};
use studio_ports::datasets::{DatasetFile, MountedDataset};
use studio_ports::roster::PersonId;
use tower_http::services::ServeFile;
use uuid::Uuid;

use crate::Shared;
use crate::error::NotebookError;
use crate::paths::plain_relative_path;
use crate::shelf::{LabCode, LabNotebook};

const CLIENT: &str = include_str!("reva.py");
const CLIENT_NAME: &str = "reva.py";
const STORY_WORKER: (&str, &str) = ("story-worker.js", include_str!("story_worker.js"));
const STORY_MODELS: (&str, &str) = ("story-models.js", include_str!("story_models.js"));
const STORY_KERNEL: (&str, &str) = ("story.py", include_str!("story.py"));
const FACULTY_ONLY: [&str; 2] = ["checks.py", "solution.ipynb"];
const SETTINGS: &str = "jupyter-lite.json";
const LISTING: &str = "api/contents/all.json";
const CONTENTS: &str = "api/contents/";
const DIRECTORY_LISTING: &str = "/all.json";
const DATASETS: &str = "datasets";
const KERNEL: &str = "@jupyterlite/pyodide-kernel-extension:kernel";
const KERNEL_ENV: [(&str, &str); 5] = [
    ("HOME", "/drive"),
    ("IPYTHONDIR", "/tmp/.ipython"),
    ("MPLCONFIGDIR", "/tmp/.matplotlib"),
    ("XDG_CACHE_HOME", "/tmp/.cache"),
    ("XDG_CONFIG_HOME", "/tmp/.config"),
];
const MEGABYTE: u64 = 1_000_000;
const NOTEBOOK_TYPE: &str = "application/x-ipynb+json";
const EPOCH: &str = "1970-01-01T00:00:00Z";
const SCRIPT_SOURCES: &str = "script-src 'self' 'unsafe-eval' 'wasm-unsafe-eval'";
const POLICY: &str = "default-src 'self'; worker-src 'self' blob:; img-src 'self' data: blob:; font-src 'self' data:; style-src 'self' 'unsafe-inline'; connect-src 'self'; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'self'";
const MISSING: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Notebook not available</title></head><body><h1>Notebooks that run in your browser are not installed on this server yet</h1><p>Your lab files are safe. Tell your faculty; they can ask the AI Lab administrators to finish the setup.</p></body></html>";

pub const BROWSER_DATASETS: PolicyField = PolicyField::number(
    "notebooks.browser_datasets_mb",
    "Datasets in browser notebooks",
    "The most data a lab that runs in the browser loads: its own dataset and the ones the student added to their notebook. A lab whose datasets are larger needs a server notebook.",
    (1, 2_000),
    200,
    "MB",
);

pub(crate) struct Served {
    pub(crate) datasets: Vec<(MountedDataset, Vec<DatasetFile>)>,
    pub(crate) too_large: bool,
    limit: u64,
}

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
    let now = state.clock.now();
    let notebook = if path == LISTING || path.starts_with("files/") || path.starts_with(CONTENTS) {
        shared.notebook_for(&caller, lab, now).await?
    } else {
        shared.notebook(lab, now).await?
    };
    let folder = path
        .strip_prefix(CONTENTS)
        .and_then(|rest| rest.strip_suffix(DIRECTORY_LISTING))
        .filter(|folder| *folder == DATASETS || folder.starts_with("datasets/"));
    let mut response = match (path.as_str(), folder) {
        (LISTING, _) => {
            let served = served(&shared, &state, &caller, &notebook).await;
            Json(listing(
                &file_names(shared.files.as_ref(), &notebook.files).await?,
                !served.datasets.is_empty(),
            ))
            .into_response()
        }
        (SETTINGS, _) => settings(&shared.browser, caller.user(), lab).await?,
        (_, Some(folder)) => {
            let served = served(&shared, &state, &caller, &notebook).await;
            Json(dataset_listing(&served, folder).ok_or(NotebookError::FileNotFound)?)
                .into_response()
        }
        (name, _) if name == STORY_WORKER.0 => typed(name, STORY_WORKER.1.into()),
        (name, _) if name == STORY_MODELS.0 => typed(name, STORY_MODELS.1.into()),
        (name, _) if name == STORY_KERNEL.0 => typed(name, STORY_KERNEL.1.into()),
        _ => match path.strip_prefix("files/") {
            Some(CLIENT_NAME) => typed(CLIENT_NAME, client(&notebook.code).into_bytes()),
            Some(name) if name.starts_with("datasets/") => {
                let served = served(&shared, &state, &caller, &notebook).await;
                dataset_file(&shared, &served, name).await?
            }
            Some(name) => lab_file(shared.files.as_ref(), &notebook, name).await?,
            None => asset(&shared.browser, &path, request).await?,
        },
    };
    let policy = format!(
        "{SCRIPT_SOURCES}{}; {POLICY}",
        page_scripts(&shared.browser, &path).await
    );
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::try_from(policy)
            .map_err(io::Error::other)
            .map_err(NotebookError::from)?,
    );
    Ok(response)
}

pub(crate) async fn served(
    shared: &Shared,
    state: &PluginState,
    caller: &Caller,
    notebook: &LabNotebook,
) -> Served {
    let person = PersonId::from_uuid(caller.user().as_uuid());
    let limit = u64::try_from(state.policy().number(&BROWSER_DATASETS))
        .unwrap_or(0)
        .saturating_mul(MEGABYTE);
    let declared = match shared.datasets.visible(person, &notebook.datasets).await {
        Ok(found) => found,
        Err(error) => {
            tracing::warn!(%error, "the browser notebook opens without the lab's datasets");
            Vec::new()
        }
    };
    let added = match shared.datasets.notebook_datasets(person).await {
        Ok(found) => found,
        Err(error) => {
            tracing::warn!(%error, "the browser notebook opens without the person's datasets");
            Vec::new()
        }
    };
    let mut chosen: BTreeMap<String, MountedDataset> = BTreeMap::new();
    for dataset in declared.into_iter().chain(added) {
        chosen.entry(dataset.slug.to_string()).or_insert(dataset);
    }
    let mut datasets = Vec::new();
    let mut total: u64 = 0;
    for dataset in chosen.into_values() {
        match shared.datasets.files(&dataset).await {
            Ok(files) => {
                total = files
                    .iter()
                    .fold(total, |total, file| total.saturating_add(file.bytes));
                datasets.push((dataset, files));
            }
            Err(error) => {
                tracing::warn!(%error, slug = %dataset.slug, "a dataset's files could not be listed for a browser notebook");
            }
        }
    }
    let too_large = total > limit;
    if too_large {
        datasets.clear();
    }
    Served {
        datasets,
        too_large,
        limit,
    }
}

async fn page_scripts(browser: &FilePath, path: &str) -> String {
    if !FilePath::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("html"))
    {
        return String::new();
    }
    let page = tokio::fs::read_to_string(browser.join(path))
        .await
        .unwrap_or_default();
    inline_script_hashes(&page)
}

fn inline_script_hashes(page: &str) -> String {
    let mut hashes = Vec::new();
    let mut rest = page;
    while let Some(start) = rest.find("<script") {
        let Some(open) = rest[start..].find('>') else {
            break;
        };
        let tag = &rest[start..start + open];
        let body = &rest[start + open + 1..];
        let Some(close) = body.find("</script>") else {
            break;
        };
        if !tag.contains("src=") && !tag.contains("application/json") {
            let digest = STANDARD.encode(Sha256::digest(&body.as_bytes()[..close]));
            hashes.push(format!(" 'sha256-{digest}'"));
        }
        rest = &body[close..];
    }
    hashes.concat()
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

fn entry(path: &str, directory: bool, size: Option<u64>, writable: bool) -> Value {
    let name = path.rsplit('/').next().unwrap_or(path);
    json!({
        "name": name,
        "path": path,
        "type": if directory {
            "directory"
        } else if is_notebook(name) {
            "notebook"
        } else {
            "file"
        },
        "mimetype": if directory { Value::Null } else { json!(media_type(name)) },
        "format": null,
        "content": null,
        "writable": writable,
        "size": size,
        "created": EPOCH,
        "last_modified": EPOCH,
    })
}

fn directory(path: &str, content: &[Value], writable: bool) -> Value {
    json!({
        "name": path.rsplit('/').next().unwrap_or(path),
        "path": path,
        "type": "directory",
        "mimetype": null,
        "format": "json",
        "content": content,
        "writable": writable,
        "size": null,
        "created": EPOCH,
        "last_modified": EPOCH,
    })
}

fn listing(names: &[String], with_datasets: bool) -> Value {
    let content: Vec<Value> = names
        .iter()
        .map(String::as_str)
        .chain([CLIENT_NAME])
        .map(|name| entry(name, false, None, true))
        .chain(with_datasets.then(|| entry(DATASETS, true, None, false)))
        .collect();
    directory("", &content, true)
}

fn dataset_listing(served: &Served, folder: &str) -> Option<Value> {
    let prefix = format!("{folder}/");
    let mut children: BTreeMap<String, Option<u64>> = BTreeMap::new();
    for (dataset, files) in &served.datasets {
        for file in files {
            let path = format!("{DATASETS}/{}/{}", dataset.slug, file.path);
            let Some(rest) = path.strip_prefix(&prefix) else {
                continue;
            };
            match rest.split_once('/') {
                Some((child, _)) => children.entry(format!("{prefix}{child}")).or_insert(None),
                None => children.entry(path.clone()).or_insert(Some(file.bytes)),
            };
        }
    }
    if children.is_empty() {
        return None;
    }
    let content: Vec<Value> = children
        .into_iter()
        .map(|(path, size)| entry(&path, size.is_none(), size, false))
        .collect();
    Some(directory(folder, &content, false))
}

async fn dataset_file(
    shared: &Shared,
    served: &Served,
    name: &str,
) -> Result<Response, NotebookError> {
    let (slug, path) = name
        .strip_prefix("datasets/")
        .and_then(|rest| rest.split_once('/'))
        .ok_or(NotebookError::FileNotFound)?;
    let dataset = served
        .datasets
        .iter()
        .find(|(dataset, files)| {
            dataset.slug.to_string() == slug && files.iter().any(|file| file.path == path)
        })
        .map(|(dataset, _)| dataset)
        .ok_or(NotebookError::FileNotFound)?;
    match shared.datasets.read(dataset, path, served.limit).await {
        Ok(Some(bytes)) => Ok(typed(path, bytes)),
        Ok(None) => Err(NotebookError::FileNotFound),
        Err(error) => Err(NotebookError::Upstream(error.to_string())),
    }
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
        Some("js") => "text/javascript",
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

fn object<'a>(map: &'a mut Map<String, Value>, key: &str) -> Option<&'a mut Map<String, Value>> {
    map.entry(key.to_owned())
        .or_insert_with(|| json!({}))
        .as_object_mut()
}

async fn settings(browser: &FilePath, user: UserId, lab: Uuid) -> Result<Response, NotebookError> {
    let text = match tokio::fs::read_to_string(browser.join(SETTINGS)).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(missing()),
        read => read?,
    };
    let mut config: Value = serde_json::from_str(&text).map_err(io::Error::other)?;
    let data = config
        .as_object_mut()
        .and_then(|config| object(config, "jupyter-config-data"))
        .ok_or_else(|| io::Error::other("jupyter-lite.json is not a settings object"))?;
    data.insert(
        "contentsStorageName".to_owned(),
        json!(format!("reva-{}-{lab}", user.as_uuid())),
    );
    data.insert("exposeAppInBrowser".to_owned(), json!(true));
    let environment = object(data, "litePluginSettings")
        .and_then(|plugins| object(plugins, KERNEL))
        .and_then(|kernel| object(kernel, "loadPyodideOptions"))
        .and_then(|options| object(options, "env"))
        .ok_or_else(|| {
            io::Error::other("jupyter-lite.json has kernel settings that are not objects")
        })?;
    for (name, value) in KERNEL_ENV {
        environment.insert(name.to_owned(), json!(value));
    }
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
