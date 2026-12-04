use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use studio_observability::IntCounter;
use studio_observability::langfuse::{Langfuse, LangfuseSettings};
use studio_ports::inference::Tier;
use studio_ports::traces::{ModelTrace, ModelTraces};
use studio_ports::value::SecretText;
use time::OffsetDateTime;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use url::Url;
use uuid::Uuid;

type Failure = Box<dyn Error + Send + Sync>;
type TestResult = Result<(), Failure>;

const WAIT: Duration = Duration::from_secs(10);
const PROMPT: &str = "What is gradient descent?";
const ANSWER: &str = "It walks downhill on the loss.";

struct Seen {
    headers: HeaderMap,
    body: Value,
}

async fn receive(
    State((seen, status)): State<(mpsc::UnboundedSender<Seen>, StatusCode)>,
    headers: HeaderMap,
    body: String,
) -> StatusCode {
    if let Ok(body) = serde_json::from_str(&body) {
        let _ = seen.send(Seen { headers, body });
    }
    status
}

async fn fake_langfuse(
    status: StatusCode,
) -> Result<(Url, mpsc::UnboundedReceiver<Seen>), Failure> {
    let (seen, received) = mpsc::unbounded_channel();
    let app = Router::new()
        .route("/api/public/otel/v1/traces", post(receive))
        .with_state((seen, status));
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok((Url::parse(&format!("http://{address}"))?, received))
}

async fn silent_langfuse() -> Result<Url, Failure> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            held.push(socket);
        }
    });
    Ok(Url::parse(&format!("http://{address}"))?)
}

fn settings(host: Url, capture_content: bool) -> LangfuseSettings {
    LangfuseSettings {
        enabled: true,
        host,
        public_key: "pk-lf-test".to_owned(),
        secret_key: SecretText::new("sk-lf-test"),
        sample_rate: 1.0,
        capture_content,
    }
}

fn counter() -> Result<IntCounter, Failure> {
    Ok(IntCounter::new("dropped", "dropped traces")?)
}

fn call(outcome: &str) -> Result<ModelTrace, Failure> {
    Ok(ModelTrace {
        id: Uuid::now_v7(),
        user: Uuid::now_v7(),
        role: Some("student".to_owned()),
        cohort: Some("BTech CSE 2024 A".to_owned()),
        source: "chat".to_owned(),
        kind: "chat".to_owned(),
        model: "student-chat".to_owned(),
        tier: Some(Tier::Student),
        at: OffsetDateTime::from_unix_timestamp(1_796_115_600)?,
        duration: Duration::from_millis(1200),
        queue_wait: Duration::from_millis(40),
        first_token: Some(Duration::from_millis(180)),
        prompt_tokens: 12,
        completion_tokens: 7,
        outcome: outcome.to_owned(),
        error: (outcome == "failed").then(|| "the router did not answer".to_owned()),
        attachments: vec!["pdf".to_owned(), "png".to_owned()],
        prompt: Some(format!(r#"[{{"role":"user","content":"{PROMPT}"}}]"#)),
        completion: Some(ANSWER.to_owned()),
    })
}

async fn next(received: &mut mpsc::UnboundedReceiver<Seen>) -> Result<Seen, Failure> {
    tokio::time::timeout(WAIT, received.recv())
        .await?
        .ok_or_else(|| "the fake Langfuse stopped".into())
}

fn spans(body: &Value) -> Vec<&Value> {
    body["resourceSpans"][0]["scopeSpans"][0]["spans"]
        .as_array()
        .map(|spans| spans.iter().collect())
        .unwrap_or_default()
}

fn attribute<'a>(span: &'a Value, key: &str) -> Option<&'a Value> {
    span["attributes"]
        .as_array()?
        .iter()
        .find(|attribute| attribute["key"] == key)
        .map(|attribute| &attribute["value"])
}

fn text<'a>(span: &'a Value, key: &str) -> Option<&'a str> {
    attribute(span, key)
        .and_then(|value| value["stringValue"].as_str().or(value["intValue"].as_str()))
}

#[tokio::test]
async fn a_call_becomes_a_trace_whose_generation_says_who_what_and_how_long() -> TestResult {
    let (host, mut received) = fake_langfuse(StatusCode::OK).await?;
    let langfuse = Langfuse::start(
        reqwest::Client::new(),
        Some(settings(host, true)),
        counter()?,
    );
    let trace = call("completed")?;

    langfuse.record(trace.clone());
    let seen = next(&mut received).await?;

    let expected = format!("Basic {}", STANDARD.encode("pk-lf-test:sk-lf-test"));
    assert_eq!(seen.headers["authorization"], expected.as_str());
    assert_eq!(seen.headers["x-langfuse-ingestion-version"], "4");
    let spans = spans(&seen.body);
    assert_eq!(spans.len(), 2);
    let (root, generation) = (spans[0], spans[1]);
    assert_eq!(root["traceId"], trace.id.simple().to_string());
    assert_eq!(generation["parentSpanId"], root["spanId"]);
    assert_eq!(
        text(root, "langfuse.user.id"),
        Some(trace.user.to_string().as_str())
    );
    assert_eq!(text(root, "langfuse.trace.name"), Some("chat"));
    assert_eq!(text(root, "langfuse.trace.metadata.role"), Some("student"));
    assert_eq!(
        text(root, "langfuse.trace.metadata.cohort"),
        Some("BTech CSE 2024 A")
    );
    assert_eq!(text(root, "langfuse.trace.metadata.tier"), Some("student"));
    assert_eq!(
        text(root, "langfuse.trace.metadata.outcome"),
        Some("completed")
    );
    assert_eq!(
        text(root, "langfuse.trace.metadata.attachment_count"),
        Some("2")
    );
    assert_eq!(
        attribute(root, "langfuse.trace.metadata.attachment_types")
            .map(|value| value["arrayValue"]["values"].clone()),
        Some(serde_json::json!([{ "stringValue": "pdf" }, { "stringValue": "png" }]))
    );
    assert_eq!(
        text(generation, "langfuse.observation.type"),
        Some("generation")
    );
    assert_eq!(
        text(generation, "langfuse.observation.model.name"),
        Some("student-chat")
    );
    let usage: Value = serde_json::from_str(
        text(generation, "langfuse.observation.usage_details").ok_or("no usage")?,
    )?;
    assert_eq!(
        usage,
        serde_json::json!({ "input": 12, "output": 7, "total": 19 })
    );
    assert_eq!(
        text(generation, "langfuse.observation.metadata.latency_ms"),
        Some("1200")
    );
    assert_eq!(
        text(
            generation,
            "langfuse.observation.metadata.time_to_first_token_ms"
        ),
        Some("180")
    );
    assert_eq!(
        text(generation, "langfuse.observation.completion_start_time"),
        Some("2026-12-01T09:00:00.18Z")
    );
    assert_eq!(
        text(generation, "langfuse.observation.level"),
        Some("DEFAULT")
    );
    assert!(
        text(generation, "langfuse.observation.input").is_some_and(|input| input.contains(PROMPT))
    );
    assert_eq!(
        text(generation, "langfuse.observation.output"),
        Some(ANSWER)
    );
    assert_eq!(
        root["endTimeUnixNano"]
            .as_str()
            .and_then(|end| end.parse::<i128>().ok()),
        Some(trace.at.unix_timestamp_nanos() + 1_200_000_000)
    );
    Ok(())
}

#[tokio::test]
async fn a_failed_call_is_an_error_with_its_reason() -> TestResult {
    let (host, mut received) = fake_langfuse(StatusCode::OK).await?;
    let langfuse = Langfuse::start(
        reqwest::Client::new(),
        Some(settings(host, true)),
        counter()?,
    );

    langfuse.record(call("failed")?);
    let seen = next(&mut received).await?;

    let generation = spans(&seen.body)[1];
    assert_eq!(
        text(generation, "langfuse.observation.level"),
        Some("ERROR")
    );
    assert_eq!(
        text(generation, "langfuse.observation.status_message"),
        Some("the router did not answer")
    );
    assert_eq!(generation["status"]["code"], 2);
    Ok(())
}

#[tokio::test]
async fn with_content_capture_off_no_prompt_or_answer_text_is_sent() -> TestResult {
    let (host, mut received) = fake_langfuse(StatusCode::OK).await?;
    let langfuse = Langfuse::start(
        reqwest::Client::new(),
        Some(settings(host, false)),
        counter()?,
    );

    assert!(langfuse.enabled());
    assert!(!langfuse.captures_content());
    langfuse.record(call("completed")?);
    let seen = next(&mut received).await?;

    let generation = spans(&seen.body)[1];
    assert!(attribute(generation, "langfuse.observation.input").is_none());
    assert!(attribute(generation, "langfuse.observation.output").is_none());
    let sent = seen.body.to_string();
    assert!(!sent.contains(PROMPT));
    assert!(!sent.contains(ANSWER));
    assert_eq!(
        text(generation, "langfuse.observation.model.name"),
        Some("student-chat")
    );
    Ok(())
}

#[tokio::test]
async fn a_langfuse_that_never_answers_never_holds_up_a_call_and_drops_are_counted() -> TestResult {
    let host = silent_langfuse().await?;
    let dropped = counter()?;
    let langfuse = Langfuse::start(
        reqwest::Client::new(),
        Some(settings(host, true)),
        dropped.clone(),
    );
    let traces: Vec<ModelTrace> = (0..5000)
        .map(|_| call("completed"))
        .collect::<Result<_, _>>()?;

    let started = Instant::now();
    for trace in traces {
        langfuse.record(trace);
    }
    let took = started.elapsed();

    assert!(
        took < Duration::from_millis(500),
        "recording 5000 traces took {took:?}"
    );
    assert!(dropped.get() > 0, "a full queue drops and counts");
    Ok(())
}

#[tokio::test]
async fn a_batch_langfuse_refuses_is_counted_as_dropped() -> TestResult {
    let (host, mut received) = fake_langfuse(StatusCode::SERVICE_UNAVAILABLE).await?;
    let dropped = counter()?;
    let langfuse = Langfuse::start(
        reqwest::Client::new(),
        Some(settings(host, true)),
        dropped.clone(),
    );

    for _ in 0..3 {
        langfuse.record(call("completed")?);
    }
    next(&mut received).await?;
    let deadline = Instant::now() + WAIT;
    while dropped.get() < 3 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert_eq!(dropped.get(), 3);
    Ok(())
}

#[tokio::test]
async fn switching_off_or_sampling_nothing_stops_sending_at_once() -> TestResult {
    let (host, mut received) = fake_langfuse(StatusCode::OK).await?;
    let langfuse: Arc<Langfuse> = Langfuse::start(reqwest::Client::new(), None, counter()?);
    assert!(!langfuse.enabled());

    let mut none = settings(host.clone(), true);
    none.sample_rate = 0.0;
    langfuse.reconfigure(Some(none));
    assert!(!langfuse.enabled());
    langfuse.record(call("completed")?);

    let mut off = settings(host.clone(), true);
    off.enabled = false;
    langfuse.reconfigure(Some(off));
    assert!(!langfuse.enabled());
    langfuse.record(call("completed")?);

    langfuse.reconfigure(Some(settings(host, true)));
    assert!(langfuse.enabled());
    let marked = call("cut_short")?;
    langfuse.record(marked.clone());
    let seen = next(&mut received).await?;

    let spans = spans(&seen.body);
    assert_eq!(spans.len(), 2, "only the call made while on was sent");
    assert_eq!(spans[0]["traceId"], marked.id.simple().to_string());
    Ok(())
}
