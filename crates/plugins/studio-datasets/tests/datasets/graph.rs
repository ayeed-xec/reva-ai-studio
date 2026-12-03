use std::collections::HashMap;
use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub const HUGE_BYTES: u64 = 3 * 1_024 * 1_024 * 1_024;

#[derive(Default)]
pub struct Seen {
    pub verifiers: Vec<String>,
    pub refreshes: Vec<String>,
}

#[derive(Default)]
struct Drive {
    seen: Mutex<Seen>,
    revoked: AtomicBool,
    base: Mutex<String>,
}

pub struct FakeGraph {
    pub url: String,
    drive: Arc<Drive>,
    task: JoinHandle<()>,
}

impl Drop for FakeGraph {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeGraph {
    pub async fn start() -> Result<Self, Box<dyn Error>> {
        let drive = Arc::new(Drive::default());
        let app = Router::new()
            .route("/{tenant}/oauth2/v2.0/token", post(token))
            .route("/v1.0/me/drive", get(drive_owner))
            .route("/v1.0/me/drive/root/children", get(root_children))
            .route("/v1.0/me/drive/items/{id}", get(item))
            .route("/v1.0/me/drive/items/{id}/children", get(children))
            .route("/v1.0/me/drive/items/{id}/content", get(content))
            .route("/download/{id}", get(download))
            .with_state(drive.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        drive
            .base
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone_from(&url);
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Ok(Self { url, drive, task })
    }

    pub fn revoke(&self) {
        self.drive.revoked.store(true, Ordering::SeqCst);
    }

    pub fn verifiers(&self) -> Vec<String> {
        self.drive
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .verifiers
            .clone()
    }

    pub fn refreshes(&self) -> Vec<String> {
        self.drive
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .refreshes
            .clone()
    }
}

fn refusal(error: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))).into_response()
}

async fn token(
    State(drive): State<Arc<Drive>>,
    Path(tenant): Path<String>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let field = |name: &str| form.get(name).map(String::as_str).unwrap_or_default();
    if tenant != "tenant-1"
        || field("client_id") != "studio-app"
        || field("client_secret") != "fixture-secret"
        || field("scope") != "Files.Read offline_access"
    {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid_client" })),
        )
            .into_response();
    }
    let mut seen = drive.seen.lock().unwrap_or_else(PoisonError::into_inner);
    match field("grant_type") {
        "authorization_code" if field("code") == "good-code" => {
            seen.verifiers.push(field("code_verifier").to_owned());
            Json(json!({
                "token_type": "Bearer",
                "access_token": "access-1",
                "refresh_token": "refresh-1"
            }))
            .into_response()
        }
        "refresh_token" if !drive.revoked.load(Ordering::SeqCst) => {
            seen.refreshes.push(field("refresh_token").to_owned());
            let next = seen.refreshes.len() + 1;
            Json(json!({
                "token_type": "Bearer",
                "access_token": format!("access-{next}"),
                "refresh_token": format!("refresh-{next}")
            }))
            .into_response()
        }
        _ => refusal("invalid_grant"),
    }
}

fn signed_in(headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("Bearer access-"))
}

fn unauthorised() -> Response {
    StatusCode::UNAUTHORIZED.into_response()
}

async fn drive_owner(headers: HeaderMap) -> Response {
    if !signed_in(&headers) {
        return unauthorised();
    }
    Json(json!({ "owner": { "user": { "displayName": "Diya Patel" } } })).into_response()
}

fn items() -> Vec<Value> {
    vec![
        json!({ "id": "notes", "name": "notes.csv", "size": 25, "file": {} }),
        json!({ "id": "lab-data", "name": "Lab data", "size": 40, "folder": { "childCount": 3 } }),
        json!({ "id": "a", "name": "a.jsonl", "size": 15, "file": {} }),
        json!({ "id": "more", "name": "more", "size": 15, "folder": { "childCount": 1 } }),
        json!({ "id": "b", "name": "b.jsonl", "size": 15, "file": {} }),
        json!({ "id": "dot", "name": ".DS_Store", "size": 6, "file": {} }),
        json!({ "id": "huge", "name": "recordings.zip", "size": HUGE_BYTES, "file": {} }),
        json!({ "id": "notebook", "name": "Class notes", "package": { "type": "oneNote" } }),
    ]
}

fn find(id: &str) -> Option<Value> {
    items().into_iter().find(|item| item["id"] == id)
}

async fn root_children(
    State(drive): State<Arc<Drive>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if !signed_in(&headers) {
        return unauthorised();
    }
    if query.get("page").map(String::as_str) == Some("2") {
        return Json(json!({ "value": [find("huge"), find("notebook")] })).into_response();
    }
    let base = drive
        .base
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    Json(json!({
        "value": [find("notes"), find("lab-data")],
        "@odata.nextLink": format!("{base}/v1.0/me/drive/root/children?page=2")
    }))
    .into_response()
}

async fn item(headers: HeaderMap, Path(id): Path<String>) -> Response {
    if !signed_in(&headers) {
        return unauthorised();
    }
    find(&id).map_or_else(
        || StatusCode::NOT_FOUND.into_response(),
        |item| Json(item).into_response(),
    )
}

async fn children(headers: HeaderMap, Path(id): Path<String>) -> Response {
    if !signed_in(&headers) {
        return unauthorised();
    }
    let value = match id.as_str() {
        "lab-data" => vec![find("a"), find("more"), find("dot")],
        "more" => vec![find("b")],
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    Json(json!({ "value": value })).into_response()
}

async fn content(
    State(drive): State<Arc<Drive>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if !signed_in(&headers) {
        return unauthorised();
    }
    let base = drive
        .base
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace("127.0.0.1", "localhost");
    Redirect::temporary(&format!("{base}/download/{id}")).into_response()
}

async fn download(headers: HeaderMap, Path(id): Path<String>) -> Response {
    if headers.contains_key(header::AUTHORIZATION) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let body: &'static [u8] = match id.as_str() {
        "notes" => b"name,score\nasha,9\nravi,7\n",
        "a" => b"{\"text\":\"one\"}\n",
        "b" => b"{\"text\":\"two\"}\n",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    body.into_response()
}
