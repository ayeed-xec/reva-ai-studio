use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde_json::{Value, json};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use studio_auth::persona::Persona::{Researcher, Student};
use studio_chat::Chat;
use studio_gateway::Gateway;
use studio_messaging::config::MessagingConfig;
use studio_plugin::Plugin;
use studio_server::adapters::Ports;
use studio_server::config::{BlobsConfig, InferenceConfig, MetricsConfig, ResearcherRouterConfig};
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

use crate::support::{TestResult, host};

const TOKEN: &str = "router-token-for-the-mock";
const RESEARCH_TOKEN: &str = "researcher-router-token-for-the-mock";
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
    chat_calls: Vec<(String, String)>,
}

type Record = Arc<Mutex<Seen>>;

async fn models(State(seen): State<Record>, headers: HeaderMap, uri: Uri) -> Json<Value> {
    note(&seen, &headers);
    if uri.path().starts_with("/researcher/") {
        return Json(json!({ "data": [{ "id": "researcher-llm" }] }));
    }
    Json(
        json!({ "data": [{ "id": "bge-small-en-v1.5" }, { "id": "first-model" }, { "id": "second-model" }] }),
    )
}

async fn chat(
    State(seen): State<Record>,
    headers: HeaderMap,
    uri: Uri,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    note(&seen, &headers);
    let model = body["model"].as_str().unwrap_or_default().to_owned();
    let authorization = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    if let Ok(mut seen) = seen.lock() {
        seen.chat_calls
            .push((uri.path().to_owned(), format!("{model} {authorization}")));
        seen.chat_models.push(model);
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
        .route("/researcher/v1/models", get(models))
        .route("/researcher/v1/chat/completions", post(chat))
        .with_state(Arc::clone(&seen));
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok((address, seen))
}

fn token_file() -> Result<PathBuf, Box<dyn std::error::Error>> {
    secret_file(TOKEN)
}

fn secret_file(token: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("studio-router-token-{}", Uuid::new_v4()));
    fs::write(&path, format!("{token}\n"))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

fn ports(
    endpoint: &str,
    token_file: PathBuf,
    default_model: Option<&str>,
) -> Result<Ports, Box<dyn std::error::Error>> {
    tiered_ports(endpoint, token_file, default_model, None)
}

fn tiered_ports(
    endpoint: &str,
    token_file: PathBuf,
    default_model: Option<&str>,
    researcher: Option<ResearcherRouterConfig>,
) -> Result<Ports, Box<dyn std::error::Error>> {
    let inference = InferenceConfig::VllmRouter {
        endpoint: Url::parse(endpoint)?,
        token_file: token_file.into(),
        default_model: default_model.map(str::to_owned),
        embedding_models: vec!["bge-small-en-v1.5".to_owned()],
        vision_models: Vec::new(),
        researcher: researcher.map(Box::new),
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
    let meter =
        studio_gateway::Gateway::new(ports.inference.clone(), ports.labs.clone()).chat_meter();
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Chat::new(
        ports.inference.clone(),
        meter,
        Arc::new(studio_ports::fakes::InMemoryRoster::new()),
        Arc::new(studio_ports::fakes::InMemoryBlobStore::new()),
    ))];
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
    assert_eq!(seen.authorization.len(), 3);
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
async fn the_model_list_keeps_the_configured_embedding_models_apart_from_chat() -> TestResult {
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
        json!({
            "models": [
                { "id": "first-model", "tier": "student", "vision": false },
                { "id": "second-model", "tier": "student", "vision": false },
            ],
            "embedding_models": [{ "id": "bge-small-en-v1.5", "tier": "student", "vision": false }],
            "tiers": [{ "tier": "student", "running": true }]
        })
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

fn research_tier(
    address: SocketAddr,
) -> Result<ResearcherRouterConfig, Box<dyn std::error::Error>> {
    Ok(ResearcherRouterConfig {
        endpoint: Url::parse(&format!("http://{address}/researcher/v1"))?,
        token_file: secret_file(RESEARCH_TOKEN)?.into(),
        embedding_models: Vec::new(),
    })
}

async fn gateway_host(ports: &Ports) -> Result<crate::support::Host, Box<dyn std::error::Error>> {
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Gateway::new(
        ports.inference.clone(),
        ports.labs.clone(),
    ))];
    host(plugins).await
}

#[tokio::test]
async fn the_gateway_sends_each_model_to_the_router_tier_that_serves_it() -> TestResult {
    let (address, seen) = serve_mock().await?;
    let ports = tiered_ports(
        &format!("http://{address}/student/v1"),
        token_file()?,
        None,
        Some(research_tier(address)?),
    )?;
    let host = gateway_host(&ports).await?;
    let cookie = host.sign_in(Researcher).await?;
    let ask =
        |model: &str| json!({ "model": model, "messages": [{ "role": "user", "content": "Hi" }] });

    let listed = host
        .send_as(&cookie, Method::GET, "/api/gateway/v1/models", None)
        .await?;
    let research = host
        .send_as(
            &cookie,
            Method::POST,
            "/api/gateway/v1/chat/completions",
            Some(&ask("researcher-llm")),
        )
        .await?;
    let class = host
        .send_as(
            &cookie,
            Method::POST,
            "/api/gateway/v1/chat/completions",
            Some(&ask("first-model")),
        )
        .await?;

    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    let ids: Vec<Value> = listed.json()?["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|card| json!([card["id"], card["kind"]]))
        .collect();
    assert_eq!(
        ids,
        [
            json!(["first-model", "chat"]),
            json!(["second-model", "chat"]),
            json!(["researcher-llm", "chat"]),
            json!(["bge-small-en-v1.5", "embedding"])
        ]
    );
    assert_eq!(research.status, StatusCode::OK, "{}", research.text);
    assert_eq!(class.status, StatusCode::OK, "{}", class.text);
    let seen = seen.lock().map_err(|_| "the mock state is poisoned")?;
    assert_eq!(
        seen.chat_calls,
        [
            (
                "/researcher/v1/chat/completions".to_owned(),
                format!("researcher-llm Bearer {RESEARCH_TOKEN}")
            ),
            (
                "/student/v1/chat/completions".to_owned(),
                format!("first-model Bearer {TOKEN}")
            ),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_student_never_reaches_the_researcher_router() -> TestResult {
    let (address, seen) = serve_mock().await?;
    let ports = tiered_ports(
        &format!("http://{address}/student/v1"),
        token_file()?,
        None,
        Some(research_tier(address)?),
    )?;
    let host = gateway_host(&ports).await?;
    let cookie = host.sign_in(Student).await?;
    let body =
        json!({ "model": "researcher-llm", "messages": [{ "role": "user", "content": "Hi" }] });

    let listed = host
        .send_as(&cookie, Method::GET, "/api/gateway/v1/models", None)
        .await?;
    host.send_as(
        &cookie,
        Method::POST,
        "/api/gateway/v1/chat/completions",
        Some(&body),
    )
    .await?;

    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    assert!(!listed.text.contains("researcher-llm"), "{}", listed.text);
    let seen = seen.lock().map_err(|_| "the mock state is poisoned")?;
    assert!(
        seen.chat_calls
            .iter()
            .all(|(path, _)| !path.starts_with("/researcher/")),
        "{:?}",
        seen.chat_calls
    );
    Ok(())
}

#[tokio::test]
async fn startup_names_the_researcher_token_file_when_it_is_missing() -> TestResult {
    let missing = std::env::temp_dir().join(format!("studio-no-token-{}", Uuid::new_v4()));

    let error = tiered_ports(
        "https://cluster.example.org/student/v1",
        token_file()?,
        None,
        Some(ResearcherRouterConfig {
            endpoint: Url::parse("https://cluster.example.org/researcher/v1")?,
            token_file: missing.clone().into(),
            embedding_models: Vec::new(),
        }),
    )
    .err()
    .map(|error| error.to_string())
    .unwrap_or_default();

    assert!(
        error.starts_with("inference.researcher.token_file"),
        "{error}"
    );
    assert!(error.contains(&missing.display().to_string()), "{error}");
    Ok(())
}
