use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde_json::{Value, json};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use studio_auth::persona::Persona::Student;
use studio_chat::Chat;
use studio_messaging::config::MessagingConfig;
use studio_plugin::Plugin;
use studio_server::adapters::Ports;
use studio_server::config::{BlobsConfig, InferenceConfig, MetricsConfig};
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

use crate::support::{TestResult, host};

const TOKEN: &str = "router-token-for-the-mock";
const STREAM: &str = concat!(
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\n",
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Gradient\"},\"finish_reason\":null}]}\n\n",
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\" descent\"},\"finish_reason\":\"stop\"}]}\n\n",
    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":4,\"total_tokens\":6,\"completion_tokens\":2}}\n\n",
    "data: [DONE]\n\n",
);

#[derive(Default)]
struct Seen {
    authorization: Vec<String>,
    chat_models: Vec<String>,
}

type Record = Arc<Mutex<Seen>>;

async fn models(State(seen): State<Record>, headers: HeaderMap) -> Json<Value> {
    note(&seen, &headers);
    Json(
        json!({ "data": [{ "id": "bge-small-en-v1.5" }, { "id": "first-model" }, { "id": "second-model" }] }),
    )
}

async fn chat(
    State(seen): State<Record>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    note(&seen, &headers);
    if let Ok(mut seen) = seen.lock() {
        seen.chat_models
            .push(body["model"].as_str().unwrap_or_default().to_owned());
    }
    ([(header::CONTENT_TYPE, "text/event-stream")], STREAM)
}

fn note(seen: &Record, headers: &HeaderMap) {
    let value = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    if let Ok(mut seen) = seen.lock() {
        seen.authorization.push(value);
    }
}

async fn serve_mock() -> Result<(SocketAddr, Record), Box<dyn std::error::Error>> {
    let seen = Record::default();
    let app = axum::Router::new()
        .route("/student/v1/models", get(models))
        .route("/student/v1/chat/completions", post(chat))
        .with_state(Arc::clone(&seen));
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok((address, seen))
}

fn token_file() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("studio-router-token-{}", Uuid::new_v4()));
    fs::write(&path, format!("{TOKEN}\n"))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

fn ports(
    endpoint: &str,
    token_file: PathBuf,
    default_model: Option<&str>,
) -> Result<Ports, Box<dyn std::error::Error>> {
    let inference = InferenceConfig::VllmRouter {
        endpoint: Url::parse(endpoint)?,
        token_file: token_file.into(),
        default_model: default_model.map(str::to_owned),
        embedding_models: vec!["bge-small-en-v1.5".to_owned()],
    };
    Ok(Ports::from_config(
        Some(&inference),
        Some(&MetricsConfig::Fake),
        &BlobsConfig::Fake,
        &MessagingConfig::default(),
        &PgPoolOptions::new().connect_lazy_with(PgConnectOptions::new()),
    )?)
}

async fn chat_host(ports: &Ports) -> Result<crate::support::Host, Box<dyn std::error::Error>> {
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Chat::new(ports.inference.clone()))];
    host(plugins).await
}

#[tokio::test]
async fn chat_streams_tokens_from_the_router_with_the_token_and_the_first_listed_model()
-> TestResult {
    let (address, seen) = serve_mock().await?;
    let ports = ports(&format!("http://{address}/student/v1"), token_file()?, None)?;
    let host = chat_host(&ports).await?;
    let cookie = host.sign_in(Student).await?;
    let body = json!({ "messages": [{ "role": "user", "content": "What is gradient descent?" }] });

    let answer = host
        .send_as(&cookie, Method::POST, "/api/chat/completions", Some(&body))
        .await?;

    assert_eq!(answer.status, StatusCode::OK);
    let tokens: Vec<&str> = answer
        .text
        .split("\n\n")
        .filter_map(|event| event.strip_prefix("event: token\ndata: "))
        .collect();
    assert_eq!(tokens, [r#"{"text":"Gradient"}"#, r#"{"text":" descent"}"#]);
    let seen = seen.lock().map_err(|_| "the mock state is poisoned")?;
    assert_eq!(seen.chat_models, ["first-model"]);
    assert_eq!(seen.authorization.len(), 2);
    assert!(
        seen.authorization
            .iter()
            .all(|value| value == &format!("Bearer {TOKEN}")),
        "{:?}",
        seen.authorization
    );
    Ok(())
}

#[tokio::test]
async fn chat_uses_the_configured_default_model_when_the_request_names_none() -> TestResult {
    let (address, seen) = serve_mock().await?;
    let ports = ports(
        &format!("http://{address}/student/v1"),
        token_file()?,
        Some("second-model"),
    )?;
    let host = chat_host(&ports).await?;
    let cookie = host.sign_in(Student).await?;
    let body = json!({ "messages": [{ "role": "user", "content": "Hello" }] });

    let answer = host
        .send_as(&cookie, Method::POST, "/api/chat/completions", Some(&body))
        .await?;

    assert_eq!(answer.status, StatusCode::OK);
    let seen = seen.lock().map_err(|_| "the mock state is poisoned")?;
    assert_eq!(seen.chat_models, ["second-model"]);
    Ok(())
}

#[tokio::test]
async fn the_model_list_leaves_out_the_configured_embedding_models() -> TestResult {
    let (address, _seen) = serve_mock().await?;
    let ports = ports(&format!("http://{address}/student/v1"), token_file()?, None)?;
    let host = chat_host(&ports).await?;
    let cookie = host.sign_in(Student).await?;

    let answer = host
        .send_as(&cookie, Method::GET, "/api/chat/models", None)
        .await?;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(
        answer.json()?,
        json!({ "models": [{ "id": "first-model" }, { "id": "second-model" }] })
    );
    Ok(())
}

#[tokio::test]
async fn chat_tells_the_user_plainly_when_the_router_is_down() -> TestResult {
    let closed = TcpListener::bind("127.0.0.1:0").await?;
    let address = closed.local_addr()?;
    drop(closed);
    let ports = ports(&format!("http://{address}/student/v1"), token_file()?, None)?;
    let host = chat_host(&ports).await?;
    let cookie = host.sign_in(Student).await?;
    let body = json!({ "messages": [{ "role": "user", "content": "Hello" }] });

    let answer = host
        .send_as(&cookie, Method::POST, "/api/chat/completions", Some(&body))
        .await?;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    let problem = answer.json()?;
    assert_eq!(
        problem["message"],
        "The model is not reachable right now. Try again in a minute."
    );
    assert!(!answer.text.contains("127.0.0.1"), "{}", answer.text);
    Ok(())
}

#[tokio::test]
async fn startup_names_the_token_file_when_it_is_missing() {
    let missing = std::env::temp_dir().join(format!("studio-no-token-{}", Uuid::new_v4()));

    let error = ports(
        "https://cluster.example.org/student/v1",
        missing.clone(),
        None,
    )
    .err()
    .map(|error| error.to_string())
    .unwrap_or_default();

    assert!(error.starts_with("inference.token_file"), "{error}");
    assert!(error.contains(&missing.display().to_string()), "{error}");
}
