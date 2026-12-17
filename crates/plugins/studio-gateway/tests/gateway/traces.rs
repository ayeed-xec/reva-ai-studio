use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::Method;
use serde_json::json;
use studio_observability::langfuse::otlp;
use studio_plugin::Caller;
use studio_ports::inference::{ModelId, Tier, ToolCall};
use studio_ports::traces::{ModelTrace, ModelTraces};
use uuid::Uuid;

use crate::metering_sources::chat_page;
use crate::support::{Failure, Lab, MODEL, TestResult, backend, lab_traced, question};

const EMAIL: &str = "asha.rao@reva.edu.in";
const NAME: &str = "Asha Rao";
const BATCH: &str = "BTech CSE 2024 A";
const EMBED: &str = "class-embed";

struct Collected {
    content: bool,
    traces: Mutex<Vec<ModelTrace>>,
}

impl Collected {
    fn new(content: bool) -> Arc<Self> {
        Arc::new(Self {
            content,
            traces: Mutex::new(Vec::new()),
        })
    }

    fn seen(&self) -> Vec<ModelTrace> {
        self.traces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    async fn wait_for(&self, count: usize) -> Result<Vec<ModelTrace>, Failure> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.seen().len() < count {
            if Instant::now() > deadline {
                return Err(format!("{} traces arrived, not {count}", self.seen().len()).into());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok(self.seen())
    }
}

impl ModelTraces for Collected {
    fn enabled(&self) -> bool {
        true
    }

    fn captures_content(&self) -> bool {
        self.content
    }

    fn record(&self, trace: ModelTrace) {
        self.traces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(trace);
    }
}

async fn named_student_in_a_batch(lab: &Lab) -> Result<Caller, Failure> {
    let student = lab.enrolled_student().await?;
    let pool = lab.state.db.pool();
    sqlx::query("UPDATE users SET email = $2, display_name = $3 WHERE id = $1")
        .bind(student.user().as_uuid())
        .bind(EMAIL)
        .bind(NAME)
        .execute(pool)
        .await?;
    let cohort = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people_cohorts (id, name, programme, year_of_study) VALUES ($1, $2, 'BTech CSE', 2)",
    )
    .bind(cohort)
    .bind(BATCH)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO people_enrolments (id, cohort_id, roll_number, display_name, email) VALUES ($1, $2, 'R24CS001', $3, $4)",
    )
    .bind(Uuid::now_v7())
    .bind(cohort)
    .bind(NAME)
    .bind(EMAIL)
    .execute(pool)
    .await?;
    Ok(student)
}

#[tokio::test]
async fn chat_playground_and_embedding_calls_are_traced_with_who_asked_and_how_it_went()
-> TestResult {
    let traces = Collected::new(true);
    let lab = lab_traced(
        backend()?
            .with_embedding_model(Tier::Student, ModelId::new(EMBED)?)
            .with_reply(["One", " two", " three"]),
        traces.clone(),
    )
    .await?;
    let student = named_student_in_a_batch(&lab).await?;

    chat_page(&lab, student.user().as_uuid(), "Explain recall", 64).await?;
    let seen = traces.wait_for(1).await?;
    lab.ask(&student, &question("Explain precision"), None)
        .await?;
    traces.wait_for(2).await?;
    lab.call(
        &student,
        Method::POST,
        "/api/gateway/v1/embeddings",
        Some(&json!({ "model": EMBED, "input": ["a sentence to embed"] })),
    )
    .await?;
    let all = traces.wait_for(3).await?;

    let chat = &seen[0];
    assert_eq!(chat.user, student.user().as_uuid());
    assert_eq!(chat.source, "chat");
    assert_eq!(chat.kind, "chat");
    assert_eq!(chat.model, MODEL);
    assert_eq!(chat.tier, Some(Tier::Student));
    assert_eq!(chat.outcome, "completed");
    assert_eq!(chat.completion_tokens, 3);
    assert!(chat.prompt_tokens > 0);
    assert!(chat.first_token.is_some());
    assert!(chat.first_token <= Some(chat.duration));
    assert!(
        chat.prompt
            .as_deref()
            .is_some_and(|prompt| prompt.contains("Explain recall"))
    );
    assert_eq!(chat.completion.as_deref(), Some("One two three"));
    assert!(chat.error.is_none());
    let sources: Vec<&str> = all.iter().map(|trace| trace.source.as_str()).collect();
    assert_eq!(sources, ["chat", "playground", "embeddings"]);
    assert_eq!(all[2].kind, "embedding");
    Ok(())
}

#[tokio::test]
async fn no_e_mail_address_or_name_of_the_person_reaches_langfuse() -> TestResult {
    let traces = Collected::new(true);
    let lab = lab_traced(backend()?.with_reply(["Fine"]), traces.clone()).await?;
    let student = named_student_in_a_batch(&lab).await?;

    lab.ask(&student, &question("How do I start?"), None)
        .await?;
    let seen = traces.wait_for(1).await?;

    let sent = otlp(&seen).to_string();
    assert!(!sent.contains(EMAIL));
    assert!(!sent.contains("asha.rao"));
    assert!(!sent.contains(NAME));
    assert!(sent.contains(&student.user().as_uuid().to_string()));
    Ok(())
}

#[tokio::test]
async fn with_content_capture_off_the_gateway_keeps_no_prompt_or_answer() -> TestResult {
    let traces = Collected::new(false);
    let lab = lab_traced(backend()?.with_reply(["Secret", " answer"]), traces.clone()).await?;
    let student = lab.enrolled_student().await?;

    chat_page(&lab, student.user().as_uuid(), "My private question", 64).await?;
    let seen = traces.wait_for(1).await?;

    assert!(seen[0].prompt.is_none());
    assert!(seen[0].completion.is_none());
    assert_eq!(seen[0].completion_tokens, 2);
    Ok(())
}

#[tokio::test]
async fn a_request_with_tools_is_traced_with_the_tool_names_but_not_their_descriptions()
-> TestResult {
    let traces = Collected::new(true);
    let lab = lab_traced(
        backend()?.with_tool_calls([ToolCall {
            id: "call-1".to_owned(),
            name: "mcp__files__read".to_owned(),
            arguments: r#"{"path": "README.md"}"#.to_owned(),
        }]),
        traces.clone(),
    )
    .await?;
    let student = lab.enrolled_student().await?;
    let body = json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": "Read the README" }],
        "tools": [
            { "type": "function", "function": {
                "name": "mcp__files__read",
                "description": "Reads with the header X-Example-Key: not-a-real-key",
                "parameters": { "type": "object", "properties": { "path": { "type": "string" } } }
            } },
            { "type": "function", "function": { "name": "mcp__shell__run" } }
        ],
        "tool_choice": "auto"
    });

    let reply = lab
        .call(
            &student,
            Method::POST,
            "/api/gateway/v1/chat/completions",
            Some(&body),
        )
        .await?;
    let seen = traces.wait_for(1).await?;

    assert_eq!(reply.status, axum::http::StatusCode::OK, "{}", reply.text);
    let prompt: serde_json::Value =
        serde_json::from_str(seen[0].prompt.as_deref().ok_or("no prompt was traced")?)?;
    assert_eq!(
        prompt[0],
        json!({ "tools": ["mcp__files__read", "mcp__shell__run"], "tool_choice": "auto" })
    );
    assert_eq!(prompt[1]["content"], "Read the README");
    let recorded = seen[0].prompt.as_deref().unwrap_or_default();
    assert!(!recorded.contains("not-a-real-key"), "{recorded}");
    assert!(!recorded.contains("properties"), "{recorded}");
    assert!(
        seen[0]
            .completion
            .as_deref()
            .is_some_and(|completion| completion.contains("[tool call mcp__files__read]")),
        "{:?}",
        seen[0].completion
    );
    Ok(())
}
