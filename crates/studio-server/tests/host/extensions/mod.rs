mod deliveries;
mod faculty;
mod host_api;
mod installing;
mod proxying;

use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use studio_auth::persona::Persona;
use studio_extension::token::KeySet;
use studio_extensions::Extensions;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::support::{Answer, Host, host_with_extensions};

pub struct Seen {
    pub path: String,
    pub headers: HeaderMap,
    pub body: Bytes,
}

#[derive(Clone)]
pub struct Fixture {
    seen: Arc<Mutex<Vec<Seen>>>,
    healthy: Arc<AtomicBool>,
    webhook_status: Arc<AtomicU16>,
    base_url: Arc<str>,
}

pub struct RunningFixture {
    pub fixture: Fixture,
    pub base_url: String,
    task: JoinHandle<()>,
}

impl Drop for RunningFixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Fixture {
    pub async fn start() -> Result<RunningFixture, Box<dyn Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let base_url = format!("http://{}", listener.local_addr()?);
        let fixture = Self {
            seen: Arc::default(),
            healthy: Arc::new(AtomicBool::new(true)),
            webhook_status: Arc::new(AtomicU16::new(200)),
            base_url: base_url.as_str().into(),
        };
        let app = Router::new().fallback(answer).with_state(fixture.clone());
        let task = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, app).await {
                eprintln!("the fixture extension stopped: {error}");
            }
        });
        Ok(RunningFixture {
            fixture,
            base_url,
            task,
        })
    }

    pub fn set_healthy(&self, healthy: bool) {
        self.healthy.store(healthy, Ordering::SeqCst);
    }

    pub fn answer_webhooks_with(&self, status: u16) {
        self.webhook_status.store(status, Ordering::SeqCst);
    }

    pub fn take(&self, path: &str) -> Vec<Seen> {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let (taken, kept) = seen.drain(..).partition(|request| request.path == path);
        *seen = kept;
        taken
    }
}

async fn answer(State(fixture): State<Fixture>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path().to_owned();
    if path == "/plugin.json" {
        return axum::Json(manifest("hello", &fixture.base_url)).into_response();
    }
    if path == "/healthz" {
        return if fixture.healthy.load(Ordering::SeqCst) {
            StatusCode::OK.into_response()
        } else {
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        };
    }
    let body = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    fixture
        .seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Seen {
            path: path.clone(),
            headers: parts.headers,
            body,
        });
    if path.starts_with("/events/") || path.starts_with("/schedules/") {
        let status = StatusCode::from_u16(fixture.webhook_status.load(Ordering::SeqCst))
            .unwrap_or(StatusCode::OK);
        return status.into_response();
    }
    if path == "/hello" {
        return (
            [(header::CONTENT_TYPE, "text/html")],
            Body::from("<!doctype html><title>Hello</title><h1>Hello</h1>"),
        )
            .into_response();
    }
    axum::Json(json!({ "method": parts.method.as_str(), "path": path })).into_response()
}

pub fn manifest(id: &str, base_url: &str) -> Value {
    json!({
        "protocol": "v1",
        "id": id,
        "name": "Hello",
        "version": "1.0.0",
        "base_url": base_url,
        "permissions": ["shell.navigate", "people.list_users", "labs.author"],
        "pages": [{ "path": "/hello", "label": "Hello", "section": "Extensions", "permission": "shell.navigate" }],
        "routes": [
            { "method": "GET", "path": "/greeting", "permission": "shell.navigate" },
            { "method": "POST", "path": "/notes/{note}", "permission": "shell.navigate" },
            { "method": "GET", "path": "/drafts", "permission": "labs.author" }
        ],
        "events": [
            { "event": "labs.published", "path": "/events/labs-published" },
            { "event": "grading.released", "path": "/events/grades-released" }
        ],
        "schedules": [{ "name": "digest", "cron": "*/5 * * * *", "path": "/schedules/digest" }]
    })
}

pub struct Installed {
    pub host: Host,
    pub extensions: Extensions,
    pub running: RunningFixture,
    pub admin: String,
    pub installation_id: String,
    pub token: String,
    pub webhook_secret: String,
}

pub async fn installed(permissions: &[&str]) -> Result<Installed, Box<dyn Error>> {
    let (host, extensions) = host_with_extensions().await?;
    let running = Fixture::start().await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let installation = expect(
        host.send_as(
            &admin,
            Method::POST,
            "/api/extensions/installations",
            Some(&json!({ "manifest": manifest("hello", &running.base_url) })),
        )
        .await?,
        StatusCode::CREATED,
    )?;
    let installation_id = installation["id"]
        .as_str()
        .ok_or("the installation has no id")?
        .to_owned();
    let approval = expect(
        host.send_as(
            &admin,
            Method::POST,
            &format!("/api/extensions/installations/{installation_id}/approval"),
            Some(&json!({ "permissions": permissions })),
        )
        .await?,
        StatusCode::OK,
    )?;
    let credential = |name: &str| {
        approval["credentials"][name]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("the approval has no {name}"))
    };
    Ok(Installed {
        token: credential("installation_token")?,
        webhook_secret: credential("webhook_secret")?,
        host,
        extensions,
        running,
        admin,
        installation_id,
    })
}

pub fn expect(answer: Answer, status: StatusCode) -> Result<Value, Box<dyn Error>> {
    let Answer {
        status: got, text, ..
    } = answer;
    if got != status {
        return Err(format!("expected {status}, got {got}: {text}").into());
    }
    if text.is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_str(&text)?)
}

impl Installed {
    pub async fn key_set(&self) -> Result<KeySet, Box<dyn Error>> {
        let answer = self
            .host
            .send(Method::GET, "/.well-known/jwks.json", None, None)
            .await?;
        Ok(serde_json::from_value(expect(answer, StatusCode::OK)?)?)
    }

    pub async fn call_host(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        let mut request = crate::support::request(method, path, None, body)?;
        request.headers_mut().insert(
            header::AUTHORIZATION,
            format!("Bearer {}", self.token).parse()?,
        );
        crate::support::answer(&self.host.app, request).await
    }

    pub fn now(&self) -> i64 {
        studio_plugin::Clock::now(self.host.clock.as_ref()).unix_timestamp()
    }
}
