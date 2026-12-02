use std::collections::VecDeque;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use studio_auth::secret::SecretString;
use studio_cluster::jupyterhub::JupyterHub;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use url::Url;

use super::TestResult;

pub const SERVICE_TOKEN: &str = "fixture-service-token";

pub struct Exchange {
    method: Method,
    path: String,
    status: StatusCode,
    body: Value,
}

pub fn reply(method: Method, path: impl Into<String>, status: u16, body: Value) -> Exchange {
    Exchange {
        method,
        path: path.into(),
        status: StatusCode::from_u16(status).unwrap_or(StatusCode::IM_A_TEAPOT),
        body,
    }
}

#[derive(Debug, Clone)]
pub struct Received {
    pub method: Method,
    pub path: String,
    pub authorization: Option<String>,
    pub body: Value,
}

#[derive(Default)]
struct Script {
    exchanges: VecDeque<Exchange>,
    received: Vec<Received>,
}

pub struct RecordedHub {
    pub url: Url,
    script: Arc<Mutex<Script>>,
}

impl RecordedHub {
    pub async fn start(exchanges: Vec<Exchange>) -> TestResult<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = Url::parse(&format!("http://{}/jupyter/", listener.local_addr()?))?;
        let script = Arc::new(Mutex::new(Script {
            exchanges: exchanges.into(),
            received: Vec::new(),
        }));
        let app = Router::new()
            .fallback(answer)
            .with_state(Arc::clone(&script));
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(Self { url, script })
    }

    pub fn client(&self) -> TestResult<JupyterHub> {
        client_for(&self.url)
    }

    pub async fn received(&self) -> Vec<Received> {
        self.script.lock().await.received.clone()
    }
}

pub fn client_for(url: &Url) -> TestResult<JupyterHub> {
    let http = reqwest::Client::builder().no_proxy().build()?;
    Ok(JupyterHub::new(
        http,
        url,
        &SecretString::new(SERVICE_TOKEN),
    )?)
}

async fn answer(
    State(script): State<Arc<Mutex<Script>>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut script = script.lock().await;
    script.received.push(Received {
        method: method.clone(),
        path: uri.path().to_owned(),
        authorization: headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
    });
    match script.exchanges.pop_front() {
        Some(exchange) if exchange.method == method && exchange.path == uri.path() => {
            (exchange.status, axum::Json(exchange.body)).into_response()
        }
        Some(exchange) => unexpected(&format!(
            "the recording expected {} {}, not {method} {}",
            exchange.method,
            exchange.path,
            uri.path()
        )),
        None => unexpected(&format!(
            "the recording has no reply left for {method} {}",
            uri.path()
        )),
    }
}

fn unexpected(message: &str) -> Response {
    (
        StatusCode::IM_A_TEAPOT,
        axum::Json(json!({ "status": 418, "message": message })),
    )
        .into_response()
}
