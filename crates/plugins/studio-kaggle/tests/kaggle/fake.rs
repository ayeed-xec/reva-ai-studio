use std::error::Error;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub const USER: &str = "asha";
pub const KEY: &str = "0123456789abcdef0123456789abcdef";
pub const HUGE_BYTES: u64 = 50 * 1_024 * 1_024 * 1_024;
const BASIC: &str = "Basic YXNoYTowMTIzNDU2Nzg5YWJjZGVmMDEyMzQ1Njc4OWFiY2RlZg==";

#[derive(Default)]
struct Kaggle {
    base: Mutex<String>,
    pushes: Mutex<Vec<Value>>,
    status: Mutex<String>,
    zip: Mutex<Vec<u8>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct FakeKaggle {
    pub url: String,
    kaggle: Arc<Kaggle>,
    task: JoinHandle<()>,
}

impl Drop for FakeKaggle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeKaggle {
    pub async fn start(zip: Vec<u8>) -> Result<Self, Box<dyn Error>> {
        let kaggle = Arc::new(Kaggle::default());
        *lock(&kaggle.zip) = zip;
        "running".clone_into(&mut lock(&kaggle.status));
        let app = Router::new()
            .route("/api/v1/datasets/list", get(list))
            .route("/api/v1/datasets/view/{owner}/{slug}", get(view))
            .route("/api/v1/datasets/download/{owner}/{slug}", get(download))
            .route("/storage/{slug}", get(storage))
            .route("/api/v1/kernels/push", post(push))
            .route("/api/v1/kernels/status", get(status))
            .route("/api/v1/kernels/output", get(output))
            .route("/outputs/{name}", get(output_file))
            .with_state(Arc::clone(&kaggle));
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        lock(&kaggle.base).clone_from(&url);
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Ok(Self { url, kaggle, task })
    }

    pub fn pushes(&self) -> Vec<Value> {
        lock(&self.kaggle.pushes).clone()
    }

    pub fn finish(&self) {
        "KernelWorkerStatus.COMPLETE".clone_into(&mut lock(&self.kaggle.status));
    }
}

fn signed_in(headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        == Some(BASIC)
}

fn refused() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "code": 401, "message": "Unauthorized" })),
    )
        .into_response()
}

fn summary(reference: &str, bytes: u64) -> Value {
    json!({
        "ref": reference,
        "title": "Iris Species",
        "subtitle": "Classify iris plants into three species",
        "totalBytes": bytes,
        "licenseName": "CC0: Public Domain",
        "lastUpdated": "2024-01-01T00:00:00Z",
        "downloadCount": 1000
    })
}

async fn list(headers: HeaderMap, Query(query): Query<Value>) -> Response {
    if !signed_in(&headers) {
        return refused();
    }
    if query.get("user").is_some() {
        return Json(json!([])).into_response();
    }
    Json(json!([
        summary("uciml/iris", 3_000),
        summary("someone/huge-images", HUGE_BYTES),
        summary("bad ref with spaces", 10),
    ]))
    .into_response()
}

async fn view(headers: HeaderMap, Path((owner, slug)): Path<(String, String)>) -> Response {
    if !signed_in(&headers) {
        return refused();
    }
    match slug.as_str() {
        "missing" => StatusCode::NOT_FOUND.into_response(),
        "huge-images" => Json(summary(&format!("{owner}/{slug}"), HUGE_BYTES)).into_response(),
        _ => Json(summary(&format!("{owner}/{slug}"), 3_000)).into_response(),
    }
}

async fn download(
    State(kaggle): State<Arc<Kaggle>>,
    headers: HeaderMap,
    Path((_owner, slug)): Path<(String, String)>,
) -> Response {
    if !signed_in(&headers) {
        return refused();
    }
    if slug == "competition-rules" {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "code": 403, "message": "You must accept this dataset's rules before downloading" })),
        )
            .into_response();
    }
    let storage = lock(&kaggle.base).replace("127.0.0.1", "localhost");
    Redirect::temporary(&format!("{storage}/storage/{slug}")).into_response()
}

async fn storage(State(kaggle): State<Arc<Kaggle>>, headers: HeaderMap) -> Response {
    if headers.contains_key(header::AUTHORIZATION) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let zip = lock(&kaggle.zip).clone();
    (
        [(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"iris.zip\"",
        )],
        zip,
    )
        .into_response()
}

async fn push(
    State(kaggle): State<Arc<Kaggle>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if !signed_in(&headers) {
        return refused();
    }
    let slug = body["slug"].as_str().unwrap_or_default().to_owned();
    lock(&kaggle.pushes).push(body);
    let version = lock(&kaggle.pushes).len();
    Json(json!({
        "ref": format!("/code/{slug}"),
        "url": format!("https://www.kaggle.com/code/{slug}"),
        "versionNumber": version,
        "error": null,
        "invalidTags": [],
        "invalidDatasetSources": [],
    }))
    .into_response()
}

async fn status(State(kaggle): State<Arc<Kaggle>>, headers: HeaderMap) -> Response {
    if !signed_in(&headers) {
        return refused();
    }
    let status = lock(&kaggle.status).clone();
    Json(json!({ "status": status, "failureMessage": "" })).into_response()
}

async fn output(State(kaggle): State<Arc<Kaggle>>, headers: HeaderMap) -> Response {
    if !signed_in(&headers) {
        return refused();
    }
    let base = lock(&kaggle.base).clone();
    Json(json!({
        "files": [
            { "url": format!("{base}/outputs/submission.csv"), "fileName": "submission.csv" },
            { "url": format!("{base}/outputs/escape"), "fileName": "../escape.txt" }
        ],
        "log": "[{\"stream_name\":\"stdout\",\"time\":1.0,\"data\":\"accuracy 0.97\\n\"}]"
    }))
    .into_response()
}

async fn output_file(Path(name): Path<String>) -> Response {
    (
        StatusCode::OK,
        Bytes::from(format!("id,species\n1,{name}\n")),
    )
        .into_response()
}
