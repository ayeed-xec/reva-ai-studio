use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use tokio::net::TcpListener;
use url::Url;

pub type TestResult = Result<(), Box<dyn std::error::Error>>;

pub const TOKEN: &str = "test-token-not-a-secret";

#[derive(Debug, Clone)]
pub struct Seen {
    pub method: Method,
    pub path: String,
    pub query: String,
    pub authorization: String,
    pub content_type: String,
    pub body: Value,
    pub text: String,
}

struct Scripted {
    method: Method,
    path: String,
    status: StatusCode,
    body: String,
}

#[derive(Default)]
struct Book {
    seen: Vec<Seen>,
    script: Vec<Scripted>,
}

type Shared = Arc<Mutex<Book>>;

pub struct Recorder {
    pub base: Url,
    book: Shared,
}

impl Recorder {
    pub async fn start() -> Result<Self, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("localhost:0").await?;
        let base = Url::parse(&format!(
            "http://localhost:{}",
            listener.local_addr()?.port()
        ))?;
        let book = Shared::default();
        let app = Router::new().fallback(serve).with_state(Arc::clone(&book));
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(Self { base, book })
    }

    pub fn answer(&self, method: Method, path: &str, status: StatusCode, body: &Value) {
        self.answer_text(method, path, status, &body.to_string());
    }

    pub fn answer_text(&self, method: Method, path: &str, status: StatusCode, body: &str) {
        lock(&self.book).script.push(Scripted {
            method,
            path: path.to_owned(),
            status,
            body: body.to_owned(),
        });
    }

    pub fn seen(&self) -> Vec<Seen> {
        lock(&self.book).seen.clone()
    }

    pub fn only(&self) -> Result<Seen, String> {
        let seen = self.seen();
        match seen.as_slice() {
            [one] => Ok(one.clone()),
            other => Err(format!("expected one request, saw {other:#?}")),
        }
    }
}

fn lock(book: &Shared) -> MutexGuard<'_, Book> {
    book.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn serve(
    State(book): State<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let header = |name| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    };
    let mut book = lock(&book);
    book.seen.push(Seen {
        method: method.clone(),
        path: uri.path().to_owned(),
        query: uri.query().unwrap_or_default().to_owned(),
        authorization: header(AUTHORIZATION),
        content_type: header(CONTENT_TYPE),
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        text: String::from_utf8_lossy(&body).into_owned(),
    });
    book.script
        .iter()
        .find(|scripted| scripted.method == method && scripted.path == uri.path())
        .map_or_else(
            || {
                (
                    StatusCode::NOT_FOUND,
                    r#"{"message":"not found"}"#.to_owned(),
                )
                    .into_response()
            },
            |scripted| (scripted.status, scripted.body.clone()).into_response(),
        )
}
