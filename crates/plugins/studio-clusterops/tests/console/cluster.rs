use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use tokio::net::TcpListener;
use url::Url;

pub const ROOT: &str = "/k8s/clusters/local";

#[derive(Debug, Clone)]
pub struct Seen {
    pub method: Method,
    pub path: String,
    pub body: Value,
}

struct Scripted {
    method: Method,
    path: String,
    status: StatusCode,
    body: Value,
    remaining: Option<usize>,
}

#[derive(Default)]
struct Book {
    seen: Vec<Seen>,
    script: Vec<Scripted>,
}

type Shared = Arc<Mutex<Book>>;

pub struct MockCluster {
    pub root: Url,
    pub origin: Url,
    book: Shared,
}

impl MockCluster {
    pub async fn start() -> Result<Self, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("localhost:0").await?;
        let origin = Url::parse(&format!(
            "http://localhost:{}",
            listener.local_addr()?.port()
        ))?;
        let root = Url::parse(&format!("{origin}{}", ROOT.trim_start_matches('/')))?;
        let book = Shared::default();
        let app = Router::new().fallback(serve).with_state(Arc::clone(&book));
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(Self { root, origin, book })
    }

    pub fn answer(&self, method: Method, path: &str, status: StatusCode, body: Value) {
        self.script(method, format!("{ROOT}{path}"), status, body, None);
    }

    pub fn answer_times(
        &self,
        times: usize,
        method: Method,
        path: &str,
        status: StatusCode,
        body: Value,
    ) {
        self.script(method, format!("{ROOT}{path}"), status, body, Some(times));
    }

    pub fn answer_rancher(&self, method: Method, path: &str, status: StatusCode, body: Value) {
        self.script(method, format!("/v3{path}"), status, body, None);
    }

    fn script(
        &self,
        method: Method,
        path: String,
        status: StatusCode,
        body: Value,
        remaining: Option<usize>,
    ) {
        lock(&self.book).script.push(Scripted {
            method,
            path,
            status,
            body,
            remaining,
        });
    }

    pub fn writes(&self) -> Vec<Seen> {
        lock(&self.book)
            .seen
            .iter()
            .filter(|seen| seen.method != Method::GET)
            .cloned()
            .collect()
    }
}

fn lock(book: &Shared) -> MutexGuard<'_, Book> {
    book.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn serve(State(book): State<Shared>, method: Method, uri: Uri, body: Bytes) -> Response {
    let mut book = lock(&book);
    book.seen.push(Seen {
        method: method.clone(),
        path: uri.path().to_owned(),
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
    });
    book.script
        .iter_mut()
        .rev()
        .find(|scripted| {
            scripted.method == method
                && scripted.path == uri.path()
                && scripted.remaining != Some(0)
        })
        .map_or_else(
            || {
                (
                    StatusCode::NOT_FOUND,
                    r#"{"message":"not found"}"#.to_owned(),
                )
                    .into_response()
            },
            |scripted| {
                scripted.remaining = scripted.remaining.map(|left| left.saturating_sub(1));
                let text = match &scripted.body {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                (scripted.status, text).into_response()
            },
        )
}
