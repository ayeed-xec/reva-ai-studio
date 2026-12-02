use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use ring::rand::SystemRandom;
use ring::signature::Ed25519KeyPair;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::client::{Entry, User};
use crate::manifest::Manifest;
use crate::token::{Claims, Persona, public_jwk, sign_request_token};

mod deliveries;
mod host_api;

const KID: &str = "fake-host";
const API: &str = "/api/extensions/v1";
const VALUE_LIMIT: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum FakeHostError {
    #[error("the fake host could not listen: {0}")]
    Listen(#[from] std::io::Error),
    #[error("the fake host could not create its signing key")]
    Key,
    #[error("the fake host could not build its HTTP client: {0}")]
    Client(#[from] reqwest::Error),
    #[error("{0}")]
    NotDeclared(String),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PublishedEvent {
    pub id: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub data: Map<String, Value>,
}

struct Reply {
    status: StatusCode,
    content_type: String,
    body: Bytes,
}

impl Reply {
    fn json(status: StatusCode, value: &impl Serialize) -> Self {
        Self {
            status,
            content_type: "application/json".to_owned(),
            body: Bytes::from(serde_json::to_vec(value).unwrap_or_default()),
        }
    }

    fn problem(status: StatusCode, code: &str, message: &str) -> Self {
        Self::json(status, &json!({ "code": code, "message": message }))
    }
}

struct Shared {
    manifest: Manifest,
    url: String,
    base_url: Mutex<String>,
    webhook_secret: Mutex<String>,
    installation_id: String,
    installation_token: String,
    user: User,
    key: Ed25519KeyPair,
    store: Mutex<HashMap<String, Entry>>,
    published: Mutex<Vec<PublishedEvent>>,
    http: reqwest::Client,
}

pub struct FakeHost {
    shared: Arc<Shared>,
    task: JoinHandle<()>,
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or_default()
}

fn rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .ok()
        .and_then(|now| {
            now.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_default()
}

fn random_token(random: &SystemRandom) -> Result<String, FakeHostError> {
    let bytes: [u8; 32] = ring::rand::generate(random)
        .map_err(|_| FakeHostError::Key)?
        .expose();
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl FakeHost {
    pub async fn start(
        manifest: Manifest,
        port: u16,
        persona: Persona,
    ) -> Result<Self, FakeHostError> {
        let random = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&random).map_err(|_| FakeHostError::Key)?;
        let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| FakeHostError::Key)?;
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await?;
        let shared = Arc::new(Shared {
            url: format!("http://{}", listener.local_addr()?),
            base_url: Mutex::new(manifest.base_url.clone()),
            webhook_secret: Mutex::new(random_token(&random)?),
            installation_id: Uuid::new_v4().to_string(),
            installation_token: random_token(&random)?,
            user: User {
                id: Uuid::new_v4().to_string(),
                display_name: "Asha Rao".to_owned(),
                email: "asha.rao@example.edu".to_owned(),
                persona,
            },
            key,
            store: Mutex::new(HashMap::new()),
            published: Mutex::new(Vec::new()),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()?,
            manifest,
        });
        let task = tokio::spawn(serve(listener, Arc::clone(&shared)));
        Ok(Self { shared, task })
    }

    pub fn url(&self) -> &str {
        &self.shared.url
    }

    pub fn installation_id(&self) -> &str {
        &self.shared.installation_id
    }

    pub fn installation_token(&self) -> &str {
        &self.shared.installation_token
    }

    pub fn webhook_secret(&self) -> String {
        locked(&self.shared.webhook_secret).clone()
    }

    pub fn user(&self) -> &User {
        &self.shared.user
    }

    pub fn published(&self) -> Vec<PublishedEvent> {
        locked(&self.shared.published).clone()
    }

    pub fn set_base_url(&self, base_url: &str) {
        base_url.clone_into(&mut locked(&self.shared.base_url));
    }

    pub fn set_webhook_secret(&self, secret: &str) {
        secret.clone_into(&mut locked(&self.shared.webhook_secret));
    }

    pub fn environment(&self) -> [(&'static str, String); 3] {
        [
            ("STUDIO_HOST_URL", self.shared.url.clone()),
            (
                "STUDIO_INSTALLATION_TOKEN",
                self.shared.installation_token.clone(),
            ),
            ("STUDIO_WEBHOOK_SECRET", self.webhook_secret()),
        ]
    }

    pub fn request_token(&self) -> Result<String, serde_json::Error> {
        self.shared.request_token()
    }

    pub async fn deliver(
        &self,
        event_type: &str,
        data: Map<String, Value>,
    ) -> Result<StatusCode, FakeHostError> {
        self.shared.deliver(event_type, data).await
    }

    pub async fn trigger(&self, schedule: &str) -> Result<StatusCode, FakeHostError> {
        self.shared.trigger(schedule).await
    }
}

async fn serve(listener: TcpListener, shared: Arc<Shared>) {
    while let Ok((stream, _)) = listener.accept().await {
        let shared = Arc::clone(&shared);
        tokio::spawn(async move {
            let service = service_fn(move |request| {
                let shared = Arc::clone(&shared);
                async move { Ok::<_, Infallible>(shared.answer(request).await) }
            });
            if let Err(error) = http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await
            {
                eprintln!("fake host connection ended: {error}");
            }
        });
    }
}

impl Shared {
    fn request_token(&self) -> Result<String, serde_json::Error> {
        let now = now_seconds();
        let claims = Claims {
            iss: self.url.clone(),
            aud: self.manifest.id.clone(),
            sub: self.user.id.clone(),
            installation_id: self.installation_id.clone(),
            persona: self.user.persona,
            permissions: self.manifest.permissions.clone(),
            jti: Uuid::new_v4().to_string(),
            iat: now,
            exp: now.saturating_add(60),
        };
        sign_request_token(&self.key, KID, &claims)
    }

    async fn answer(&self, request: Request<Incoming>) -> Response<Full<Bytes>> {
        let method = request.method().clone();
        let path = request.uri().path().to_owned();
        let query = request.uri().query().map(str::to_owned);
        let authorization = request.headers().get(AUTHORIZATION).cloned();
        let content_type = request.headers().get(CONTENT_TYPE).cloned();
        let body = request
            .into_body()
            .collect()
            .await
            .map(http_body_util::Collected::to_bytes)
            .unwrap_or_default();
        let reply = self
            .route(
                &method,
                &path,
                query.as_deref(),
                authorization,
                content_type,
                body,
            )
            .await;
        let mut response = Response::new(Full::new(reply.body));
        *response.status_mut() = reply.status;
        if let Ok(value) = HeaderValue::from_str(&reply.content_type) {
            response.headers_mut().insert(CONTENT_TYPE, value);
        }
        response
    }

    async fn route(
        &self,
        method: &Method,
        path: &str,
        query: Option<&str>,
        authorization: Option<HeaderValue>,
        content_type: Option<HeaderValue>,
        body: Bytes,
    ) -> Reply {
        let proxy_prefix = format!("/api/ext/{}", self.manifest.id);
        if method == Method::GET && path == "/.well-known/jwks.json" {
            return Reply::json(
                StatusCode::OK,
                &json!({ "keys": [public_jwk(&self.key, KID)] }),
            );
        }
        if let Some(rest) = path.strip_prefix(API).filter(|rest| rest.starts_with('/')) {
            let expected = format!("Bearer {}", self.installation_token);
            if authorization.as_ref().and_then(|value| value.to_str().ok())
                != Some(expected.as_str())
            {
                return Reply::problem(
                    StatusCode::UNAUTHORIZED,
                    "invalid_installation_token",
                    "Send the installation token the fake host printed.",
                );
            }
            return self.api(method, rest, &body);
        }
        if let Some(rest) = path
            .strip_prefix(&proxy_prefix)
            .filter(|rest| rest.starts_with('/'))
        {
            return self.proxy(method, rest, query, content_type, body).await;
        }
        if method == Method::POST {
            if let Some(event_type) = path.strip_prefix("/fake/events/") {
                let data = serde_json::from_slice(&body).unwrap_or_default();
                return deliveries::delivery_reply(self.deliver(event_type, data).await);
            }
            if let Some(name) = path.strip_prefix("/fake/schedules/") {
                return deliveries::delivery_reply(self.trigger(name).await);
            }
        }
        if method == Method::GET && path == "/fake/events" {
            return Reply::json(StatusCode::OK, &*locked(&self.published));
        }
        Reply::problem(
            StatusCode::NOT_FOUND,
            "not_found",
            &format!("The fake host has no {method} {path}."),
        )
    }

    async fn proxy(
        &self,
        method: &Method,
        rest: &str,
        query: Option<&str>,
        content_type: Option<HeaderValue>,
        body: Bytes,
    ) -> Reply {
        let Some(permission) = self.manifest.permission_for(method.as_str(), rest) else {
            return Reply::problem(
                StatusCode::NOT_FOUND,
                "not_found",
                &format!("{} declares no {method} {rest}.", self.manifest.id),
            );
        };
        if !self
            .manifest
            .permissions
            .iter()
            .any(|approved| approved == permission)
        {
            return Reply::problem(
                StatusCode::FORBIDDEN,
                "permission_required",
                &format!("This needs the {permission} permission."),
            );
        }
        let Ok(token) = self.request_token() else {
            return Reply::problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "token_failed",
                "The fake host could not sign a request token.",
            );
        };
        let base_url = locked(&self.base_url).clone();
        let query = query.map(|query| format!("?{query}")).unwrap_or_default();
        let mut request = self
            .http
            .request(method.clone(), format!("{base_url}{rest}{query}"))
            .bearer_auth(token)
            .body(body);
        if let Some(content_type) = content_type {
            request = request.header(CONTENT_TYPE, content_type);
        }
        let Ok(response) = request.send().await else {
            return Reply::problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "extension_unavailable",
                "This extension is not responding. Start it, then try again.",
            );
        };
        let status = response.status();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_owned();
        Reply {
            status,
            content_type,
            body: response.bytes().await.unwrap_or_default(),
        }
    }
}
