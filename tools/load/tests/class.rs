use std::error::Error;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, extract::State};
use serde_json::{Value, json};
use studio_load::accounts;
use studio_load::class::{self, PreflightError};
use studio_load::host::Host;
use studio_load::report::Report;
use studio_load::scenario::Scenario;
use tokio::net::TcpListener;

type TestResult = Result<(), Box<dyn Error>>;

const PASSWORD: &str = "synthetic password for every student";

#[derive(Clone, Default)]
struct Gateway {
    calls: Arc<AtomicU32>,
}

async fn sign_in(Json(body): Json<Value>) -> Response {
    if body["password"] != PASSWORD {
        return problem(StatusCode::UNAUTHORIZED, "wrong_credentials");
    }
    let cookie = format!(
        "__Host-studio_session=session-of-{}; Path=/; Secure; HttpOnly; SameSite=Lax",
        body["username"].as_str().unwrap_or_default()
    );
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response()
}

async fn models(headers: HeaderMap) -> Response {
    if !signed_in(&headers) {
        return problem(StatusCode::UNAUTHORIZED, "sign_in_required");
    }
    Json(json!({ "models": [{ "id": "student-chat" }] })).into_response()
}

async fn chat(headers: HeaderMap) -> Response {
    if !signed_in(&headers) {
        return problem(StatusCode::UNAUTHORIZED, "sign_in_required");
    }
    stream(
        "event: token\ndata: {\"text\":\"A\"}\n\nevent: token\ndata: {\"text\":\" tensor\"}\n\nevent: done\ndata: {\"reason\":\"stop\",\"prompt_tokens\":12,\"completion_tokens\":2}\n\n",
    )
}

async fn open_lab(headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if !signed_in(&headers) || body["lab_id"] != "tensors-101" {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "unknown_lab");
    }
    Json(json!({ "lab_token": "lab-token-for-tensors-101" })).into_response()
}

async fn gateway(State(gateway): State<Gateway>, headers: HeaderMap) -> Response {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    if bearer != Some("Bearer lab-token-for-tensors-101") {
        return problem(StatusCode::UNAUTHORIZED, "lab_token_required");
    }
    if gateway.calls.fetch_add(1, Ordering::SeqCst) == 1 {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, "1")],
            Json(json!({ "code": "queue_full", "message": "You are number 1 in the queue." })),
        )
            .into_response();
    }
    stream(
        "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"A\"}}]}\n\ndata: [DONE]\n\n",
    )
}

async fn not_found() -> Response {
    problem(StatusCode::NOT_FOUND, "not_found")
}

fn signed_in(headers: &HeaderMap) -> bool {
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|cookie| cookie.starts_with("__Host-studio_session=session-of-"))
}

fn stream(body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

fn problem(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "code": code, "message": code }))).into_response()
}

fn r0_host() -> Router {
    Router::new()
        .route("/api/auth/local/sign-in", post(sign_in))
        .route("/api/chat/models", get(models))
        .route("/api/chat/completions", post(chat))
        .fallback(not_found)
}

fn r1_host() -> Router {
    r0_host()
        .route("/api/notebooks/sessions", post(open_lab))
        .route(
            "/api/gateway/v1/chat/completions",
            post(gateway).with_state(Gateway::default()),
        )
}

async fn serve(app: Router) -> Result<String, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(format!("http://{address}"))
}

fn scenario(host: &str, class_size: u32) -> Result<Scenario, Box<dyn Error>> {
    let text = format!(
        r#"
        host = "{host}"
        class_size = {class_size}
        rounds = 2
        ramp_seconds = 0.2
        ask_every_seconds = 0.1

        [lab]
        id = "tensors-101"

        [thresholds]
        max_p95_seconds = 30
        min_success_percent = 100
        max_first_token_p95_seconds = 30
        "#
    );
    Ok(Scenario::parse(&text, Path::new("class.toml"))?)
}

fn roster(class_size: u32, password: &str) -> Result<Vec<accounts::Account>, Box<dyn Error>> {
    let text = (1..=class_size)
        .map(|seat| {
            format!("[[account]]\nusername = \"student-{seat:03}\"\npassword = \"{password}\"\n")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let size = NonZeroU32::new(class_size).ok_or("a class has at least one student")?;
    Ok(accounts::parse(&text, Path::new("accounts.toml"), size)?)
}

async fn attend(app: Router, class_size: u32) -> Result<Value, Box<dyn Error>> {
    let scenario = scenario(&serve(app).await?, class_size)?;
    let accounts = roster(class_size, PASSWORD)?;
    let host = Arc::new(Host::new(&scenario.host)?);
    let plan = class::prepare(&host, &scenario, &accounts).await?;
    let samples = class::run(host, &scenario, accounts, &plan).await?;
    let report = Report::new(&scenario, &plan, &samples);
    assert!(report.passed(), "{report}");
    Ok(serde_json::to_value(&report)?)
}

fn flow<'a>(report: &'a Value, name: &str) -> Option<&'a Value> {
    report["flows"]
        .as_array()?
        .iter()
        .find(|summary| summary["flow"] == name)
}

#[tokio::test]
async fn skips_the_lab_flow_while_the_host_does_not_serve_its_routes() -> TestResult {
    let report = attend(r0_host(), 5).await?;

    assert_eq!(report["lab"]["state"], "skipped");
    assert_eq!(report["lab"]["absent_route"], "/api/notebooks/sessions");
    let chat = flow(&report, "chat").ok_or("no chat summary")?;
    assert_eq!(chat["requests"], 10);
    assert_eq!(chat["succeeded"], 10);
    assert!(chat["first_token"]["p95_seconds"].is_number());
    assert_eq!(flow(&report, "lab_call"), None);
    Ok(())
}

#[tokio::test]
async fn counts_the_wait_behind_a_full_gateway_queue() -> TestResult {
    let report = attend(r1_host(), 1).await?;

    assert_eq!(report["lab"]["state"], "run");
    let lab_call = flow(&report, "lab_call").ok_or("no lab call summary")?;
    assert_eq!(lab_call["succeeded"], 2);
    let longest_wait = lab_call["queue_wait"]["p95_seconds"]
        .as_f64()
        .ok_or("no queue wait")?;
    assert!(longest_wait >= 1.0, "queue wait was {longest_wait} s");
    Ok(())
}

#[tokio::test]
async fn refuses_to_start_a_class_whose_first_account_cannot_sign_in() -> TestResult {
    let scenario = scenario(&serve(r0_host()).await?, 2)?;
    let accounts = roster(2, "not the password")?;
    let host = Host::new(&scenario.host)?;

    let refused = class::prepare(&host, &scenario, &accounts).await;

    assert!(matches!(
        refused,
        Err(PreflightError::SignIn { username, .. }) if username == "student-001"
    ));
    Ok(())
}
