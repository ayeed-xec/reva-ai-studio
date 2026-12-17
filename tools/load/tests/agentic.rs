use std::error::Error;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::{Value, json};
use studio_load::drill::agentic::{self, AgenticRamp, Bearer};
use studio_load::drill::{self, DrillError, DrillReport};
use tokio::net::TcpListener;

type TestResult = Result<(), Box<dyn Error>>;

const TOKEN: &str = "synthetic-token";
const MODEL: &str = "campus-chat";

#[derive(Clone, Default)]
struct Fake {
    state: Arc<Mutex<Seen>>,
}

#[derive(Default)]
struct Seen {
    requests: usize,
    tool_answers: usize,
    text_answers: usize,
    thinking_off: usize,
    thinking_unset: usize,
    misshapen: usize,
    in_flight: usize,
    overloaded: bool,
    hold: Duration,
    fail_every: Option<usize>,
    overload_above: Option<usize>,
    context_limit: Option<usize>,
    stall_after: Option<usize>,
    without_usage: bool,
}

enum Reply {
    ToolCall { prompt_tokens: usize, usage: bool },
    Text { prompt_tokens: usize, usage: bool },
    Refuse(StatusCode, &'static str),
    Stall,
}

impl Fake {
    fn with<T>(&self, change: impl FnOnce(&mut Seen) -> T) -> T {
        change(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn well_shaped(body: &Value) -> bool {
    let messages = body["messages"].as_array().map_or(&[][..], Vec::as_slice);
    let answered = match messages {
        [.., call, result] if result["role"] == "tool" => {
            call["tool_calls"][0]["id"] == result["tool_call_id"]
                && result["content"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty())
        }
        [.., last] => last["role"] == "user",
        [] => false,
    };
    answered
        && body["model"] == MODEL
        && body["stream"] == true
        && body["stream_options"]["include_usage"] == true
        && body["tools"]
            .as_array()
            .is_some_and(|tools| tools.len() == 3)
        && body["max_tokens"].as_u64().is_some()
}

fn decide(seen: &mut Seen, body: &Value) -> Reply {
    seen.requests += 1;
    seen.in_flight += 1;
    match body.pointer("/chat_template_kwargs/enable_thinking") {
        Some(Value::Bool(false)) => seen.thinking_off += 1,
        None => seen.thinking_unset += 1,
        Some(_) => seen.misshapen += 1,
    }
    if !well_shaped(body) {
        seen.misshapen += 1;
    }
    let prompt_tokens = body["messages"].to_string().len() / 4;
    if seen.stall_after.is_some_and(|after| seen.requests > after) {
        return Reply::Stall;
    }
    if seen
        .context_limit
        .is_some_and(|limit| prompt_tokens > limit)
    {
        return Reply::Refuse(
            StatusCode::BAD_REQUEST,
            "This model's maximum context length is 131072 tokens. However, you requested more tokens.",
        );
    }
    if seen
        .overload_above
        .is_some_and(|most| seen.in_flight > most)
    {
        seen.overloaded = true;
    }
    if seen.overloaded {
        return Reply::Refuse(StatusCode::SERVICE_UNAVAILABLE, "the router is overloaded");
    }
    if seen
        .fail_every
        .is_some_and(|every| seen.requests.is_multiple_of(every))
    {
        return Reply::Refuse(StatusCode::INTERNAL_SERVER_ERROR, "engine fell over");
    }
    let usage = !seen.without_usage;
    let after_tool = body["messages"]
        .as_array()
        .and_then(|messages| messages.last())
        .is_some_and(|last| last["role"] == "tool");
    if after_tool {
        seen.text_answers += 1;
        Reply::Text {
            prompt_tokens,
            usage,
        }
    } else {
        seen.tool_answers += 1;
        Reply::ToolCall {
            prompt_tokens,
            usage,
        }
    }
}

fn stream(deltas: &[Value], prompt_tokens: usize, usage: bool) -> Response {
    let mut pieces: Vec<Value> = deltas
        .iter()
        .map(|delta| json!({ "choices": [{ "index": 0, "delta": delta }] }))
        .collect();
    if usage {
        pieces.push(json!({
            "choices": [],
            "usage": { "prompt_tokens": prompt_tokens, "completion_tokens": deltas.len() - 1 },
        }));
    }
    let mut lines: Vec<String> = pieces
        .iter()
        .map(|piece| format!("data: {piece}"))
        .collect();
    lines.push("data: [DONE]\n\n".to_owned());
    let body = lines.join("\n\n");
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

async fn completions(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let expected = format!("Bearer {TOKEN}");
    if headers
        .get(header::AUTHORIZATION)
        .is_none_or(|value| value.as_bytes() != expected.as_bytes())
    {
        let refusal = json!({ "error": { "message": "the token is not known" } });
        return (StatusCode::UNAUTHORIZED, Json(refusal)).into_response();
    }
    let (reply, hold) = fake.with(|seen| (decide(seen, &body), seen.hold));
    tokio::time::sleep(hold).await;
    let call = fake.with(|seen| {
        seen.in_flight -= 1;
        seen.requests
    });
    match reply {
        Reply::Stall => {
            tokio::time::sleep(Duration::from_secs(30)).await;
            StatusCode::GATEWAY_TIMEOUT.into_response()
        }
        Reply::Refuse(status, message) => {
            (status, Json(json!({ "error": { "message": message } }))).into_response()
        }
        Reply::ToolCall {
            prompt_tokens,
            usage,
        } => stream(
            &[
                json!({ "role": "assistant" }),
                json!({ "tool_calls": [{
                    "index": 0,
                    "id": format!("call-{call}"),
                    "type": "function",
                    "function": { "name": "read_file", "arguments": "{\"pa" },
                }] }),
                json!({ "tool_calls": [{
                    "index": 0,
                    "function": { "arguments": "th\":\"a.py\"}" },
                }] }),
            ],
            prompt_tokens,
            usage,
        ),
        Reply::Text {
            prompt_tokens,
            usage,
        } => stream(
            &[
                json!({ "role": "assistant" }),
                json!({ "content": "The file " }),
                json!({ "content": "is read." }),
            ],
            prompt_tokens,
            usage,
        ),
    }
}

async fn serve(fake: Fake) -> Result<String, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let app = Router::new()
        .route("/v1/chat/completions", post(completions))
        .with_state(fake);
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(format!("http://{address}/v1"))
}

fn ramp(base_url: &str, rest: &str) -> Result<AgenticRamp, DrillError> {
    drill::parse(
        &format!(
            r#"
            base_url = "{base_url}"
            model = "{MODEL}"
            ramp_seconds = 0
            failure_pause_seconds = 0.05
            tool_result_tokens = 50
            {rest}
            "#
        ),
        Path::new("agentic.toml"),
    )
}

fn errors(report: &DrillReport, kind: &str) -> usize {
    report
        .steps
        .iter()
        .filter_map(|step| step.errors.get(kind))
        .sum()
}

#[tokio::test]
async fn ramp_answers_tool_calls_and_text_and_holds_every_step() -> TestResult {
    let fake = Fake::default();
    fake.with(|seen| seen.hold = Duration::from_millis(5));
    let base_url = serve(fake.clone()).await?;
    let config = ramp(&base_url, "steps = [2, 4]\nstep_seconds = 0.4\nturns = 4")?;

    let report = agentic::run(config, Bearer::parse(TOKEN)?).await?;

    assert!(report.passed, "{report}");
    assert_eq!(report.steps.len(), 2);
    assert_eq!(report.measures.get("last_good_concurrency"), Some(&4.0));
    for step in &report.steps {
        assert!(
            step.requests > 0 && step.requests == step.succeeded,
            "{report}"
        );
        assert!(step.sessions_started >= step.sessions_finished, "{report}");
        assert!(step.sessions_finished > 0, "{report}");
        assert!(
            step.tool_call_answers > 0 && step.tool_call_answers < step.succeeded,
            "{report}"
        );
        assert!(step.prompt_tokens_p95 > step.prompt_tokens_p50, "{report}");
        assert!(step.output_tokens_per_second_total > 0.0, "{report}");
    }
    let (requests, tools, texts, thinking_off, misshapen) = fake.with(|seen| {
        (
            seen.requests,
            seen.tool_answers,
            seen.text_answers,
            seen.thinking_off,
            seen.misshapen,
        )
    });
    assert!(tools > 0 && texts > 0);
    assert_eq!(thinking_off, requests);
    assert_eq!(misshapen, 0);
    let json = serde_json::to_value(&report)?;
    assert_eq!(json["drill"], "agentic-ramp");
    assert_eq!(json["steps"][1]["concurrency"], 4);
    assert!(json["steps"][0]["first_token_p95_seconds"].is_number());
    let printed = report.to_string();
    assert!(printed.contains("tok/s all"), "{printed}");
    assert!(
        printed.contains("last good step: 4 concurrent sessions"),
        "{printed}"
    );
    Ok(())
}

#[tokio::test]
async fn ramp_counts_errors_by_kind_and_goes_on_above_the_floor() -> TestResult {
    let fake = Fake::default();
    fake.with(|seen| {
        seen.hold = Duration::from_millis(2);
        seen.fail_every = Some(20);
    });
    let base_url = serve(fake.clone()).await?;
    let config = ramp(
        &base_url,
        "steps = [2, 4]\nstep_seconds = 0.5\nmin_success_percent = 80",
    )?;

    let report = agentic::run(config, Bearer::parse(TOKEN)?).await?;

    assert!(report.passed, "{report}");
    assert_eq!(report.steps.len(), 2);
    let failed = errors(&report, "http 500");
    assert!(failed > 0, "{report}");
    assert_eq!(
        report
            .steps
            .iter()
            .map(|step| step.sessions_failed)
            .sum::<usize>(),
        failed
    );
    assert!(
        report
            .notes
            .contains(&"first http 500 failure said: engine fell over".to_owned()),
        "{report}"
    );
    let answers = report
        .flows
        .iter()
        .find(|flow| flow.flow == "answer")
        .ok_or("no answer flow")?;
    assert_eq!(answers.failures.get("http 500"), Some(&failed));
    Ok(())
}

#[tokio::test]
async fn ramp_stops_at_the_first_step_that_does_not_hold() -> TestResult {
    let fake = Fake::default();
    fake.with(|seen| {
        seen.hold = Duration::from_millis(30);
        seen.overload_above = Some(3);
    });
    let base_url = serve(fake.clone()).await?;
    let config = ramp(&base_url, "steps = [2, 6, 12]\nstep_seconds = 0.5")?;

    let report = agentic::run(config, Bearer::parse(TOKEN)?).await?;

    assert!(!report.passed, "{report}");
    assert_eq!(report.steps.len(), 2, "{report}");
    assert!(report.steps[0].held && !report.steps[1].held, "{report}");
    assert!(errors(&report, "http 503") > 0, "{report}");
    assert_eq!(report.measures.get("last_good_concurrency"), Some(&2.0));
    let printed = report.to_string();
    assert!(
        printed.contains("last good step: 2 concurrent sessions"),
        "{printed}"
    );
    assert!(
        printed.contains("the ramp stopped at 6 concurrent sessions; steps not run: 12"),
        "{printed}"
    );
    assert!(printed.contains("FAIL  step 6: success"), "{printed}");
    Ok(())
}

#[tokio::test]
async fn sessions_end_at_the_context_ceiling() -> TestResult {
    let fake = Fake::default();
    let base_url = serve(fake.clone()).await?;
    let config = ramp(
        &base_url,
        "steps = [2]\nstep_seconds = 0.4\nturns = 200\nmax_context_tokens = 400",
    )?;

    let report = agentic::run(config, Bearer::parse(TOKEN)?).await?;

    assert!(report.passed, "{report}");
    let step = &report.steps[0];
    assert!(step.sessions_finished > 1, "{report}");
    assert!(
        step.prompt_tokens_p95.is_some_and(|tokens| tokens < 800),
        "{report}"
    );
    Ok(())
}

#[tokio::test]
async fn ramp_reports_context_length_refusals_and_timeouts() -> TestResult {
    let refusing = Fake::default();
    refusing.with(|seen| seen.context_limit = Some(300));
    let base_url = serve(refusing).await?;
    let config = ramp(
        &base_url,
        "steps = [2]\nstep_seconds = 0.3\nmin_success_percent = 0",
    )?;

    let refused = agentic::run(config, Bearer::parse(TOKEN)?).await?;

    assert!(errors(&refused, "context length") > 0, "{refused}");

    let stalling = Fake::default();
    stalling.with(|seen| seen.stall_after = Some(1));
    let base_url = serve(stalling).await?;
    let config = ramp(
        &base_url,
        "steps = [2]\nstep_seconds = 0.6\nrequest_timeout_seconds = 0.1",
    )?;

    let stalled = agentic::run(config, Bearer::parse(TOKEN)?).await?;

    assert!(!stalled.passed, "{stalled}");
    assert!(errors(&stalled, "timeout") > 0, "{stalled}");
    assert_eq!(stalled.steps[0].succeeded, 0);
    assert_eq!(stalled.measures.get("last_good_concurrency"), Some(&0.0));
    Ok(())
}

#[tokio::test]
async fn thinking_can_be_left_on_and_missing_usage_is_estimated() -> TestResult {
    let fake = Fake::default();
    fake.with(|seen| seen.without_usage = true);
    let base_url = serve(fake.clone()).await?;
    let config = ramp(
        &base_url,
        "steps = [1]\nstep_seconds = 0.2\nenable_thinking = true",
    )?;

    let report = agentic::run(config, Bearer::parse(TOKEN)?).await?;

    assert!(report.passed, "{report}");
    let (requests, thinking_unset) = fake.with(|seen| (seen.requests, seen.thinking_unset));
    assert_eq!(thinking_unset, requests);
    assert!(report.steps[0].prompt_tokens_p50.is_some(), "{report}");
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("token counts are estimates")),
        "{report}"
    );
    Ok(())
}

#[tokio::test]
async fn ramp_does_not_start_when_the_token_is_refused() -> TestResult {
    let fake = Fake::default();
    let base_url = serve(fake.clone()).await?;
    let config = ramp(&base_url, "steps = [2]\nstep_seconds = 0.2")?;

    let refused = agentic::run(config, Bearer::parse("another-token")?).await;

    let message = refused.err().ok_or("the ramp ran")?.to_string();
    assert!(message.contains("http 401"), "{message}");
    assert!(message.contains("the ramp did not start"), "{message}");
    assert!(!message.contains("another-token"), "{message}");
    assert_eq!(fake.with(|seen| seen.requests), 0);
    Ok(())
}
