use std::collections::BTreeMap;
use std::num::NonZeroU32;

use axum::http::{Method, StatusCode};
use futures::StreamExt;
use serde_json::json;
use studio_ports::inference::{
    ChatMessage, ChatRequest, ModelId, Role, StreamEvent, Thinking, Tier,
};
use studio_ports::metering::MeteredChat;
use uuid::Uuid;

use crate::support::{
    Failure, Lab, MODEL, RESEARCH_MODEL, TestResult, admin, both_tiers, lab, question, researcher,
    student,
};

const CHAT: &str = "/api/gateway/v1/chat/completions";
const EMBEDDINGS: &str = "/api/gateway/v1/embeddings";
const EMBED: &str = "class-embed";

pub async fn chat_page(lab: &Lab, user: Uuid, text: &str, max: u32) -> Result<u32, Failure> {
    let mut answer = lab
        .meter
        .chat(
            &lab.state,
            MeteredChat {
                user,
                tier: Tier::Student,
                request: ChatRequest {
                    model: ModelId::new(MODEL)?,
                    messages: vec![ChatMessage {
                        role: Role::User,
                        content: text.to_owned(),
                        images: Vec::new(),
                    }],
                    max_tokens: NonZeroU32::new(max).ok_or("max must be positive")?,
                    thinking: Thinking::Off,
                    user: None,
                },
            },
        )
        .await?;
    let mut tokens = 0;
    while let Some(event) = answer.next().await {
        if let StreamEvent::Token(_) = event? {
            tokens += 1;
        }
    }
    Ok(tokens)
}

#[tokio::test]
async fn every_way_of_asking_the_model_is_metered_with_its_source_tier_and_key() -> TestResult {
    let backend = both_tiers()?
        .with_embedding_model(Tier::Student, ModelId::new(EMBED)?)
        .with_reply(["One", " two", " three"]);
    let lab = lab(backend).await?;
    let ananya = lab.enrolled_student().await?;
    let ravi = researcher();

    let playground = lab.ask(&ananya, &question("Explain recall"), None).await?;
    let token = lab.mint(&ananya, "g09-class").await?;
    let in_lab = lab
        .ask(&ananya, &question("Explain precision"), Some(&token))
        .await?;
    let secret = lab.key_secret(&ananya).await?;
    let by_key = lab
        .with_key(
            &secret,
            Method::POST,
            CHAT,
            Some(&question("From my laptop")),
        )
        .await?;
    let embedded = lab
        .call(
            &ananya,
            Method::POST,
            EMBEDDINGS,
            Some(&json!({ "model": EMBED, "input": ["a sentence to embed"] })),
        )
        .await?;
    let research = lab
        .ask(
            &ravi,
            &json!({
                "model": RESEARCH_MODEL,
                "messages": [{ "role": "user", "content": "Plan" }],
                "stream": true
            }),
            None,
        )
        .await?;
    let chatted = chat_page(&lab, ananya.user().as_uuid(), "From the chat page", 64).await?;

    for reply in [&playground, &in_lab, &by_key, &embedded, &research] {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    }
    assert_eq!(chatted, 3);
    let rows = lab.sources(6).await?;
    assert_eq!(rows.len(), 6);
    let by_source: BTreeMap<&str, _> = rows
        .iter()
        .filter(|row| row.user_id == ananya.user().as_uuid())
        .map(|row| (row.source.as_str(), row))
        .collect();
    assert_eq!(
        by_source.keys().copied().collect::<Vec<_>>(),
        ["api_key", "chat", "embeddings", "lab", "playground"]
    );
    let key_id = lab
        .call(&ananya, Method::GET, "/api/gateway/access-keys", None)
        .await?
        .json()?["keys"][0]["id"]
        .as_str()
        .map(str::to_owned);
    assert_eq!(
        by_source["api_key"].access_key_id.map(|id| id.to_string()),
        key_id
    );
    assert_eq!(by_source["playground"].access_key_id, None);
    assert_eq!(by_source["chat"].tier.as_deref(), Some("student"));
    assert_eq!(by_source["chat"].completion_tokens, 3);
    assert_eq!(by_source["chat"].outcome, "completed");
    assert_eq!(by_source["embeddings"].completion_tokens, 0);
    assert!(by_source["embeddings"].prompt_tokens > 0);
    let research_row = rows
        .iter()
        .find(|row| row.user_id == ravi.user().as_uuid())
        .ok_or("the researcher's request was not recorded")?;
    assert_eq!(research_row.tier.as_deref(), Some("researcher"));
    assert_eq!(research_row.source, "playground");
    Ok(())
}

#[tokio::test]
async fn the_daily_totals_match_the_single_requests() -> TestResult {
    let lab = lab(both_tiers()?.with_reply(["a", " b"])).await?;
    let ananya = student();
    for text in ["first question", "second question", "third"] {
        lab.ask(&ananya, &question(text), None).await?;
    }
    chat_page(&lab, ananya.user().as_uuid(), "four words in here", 64).await?;
    lab.settled(ananya.user().as_uuid(), 4).await?;

    let (input, output): (i64, i64) = sqlx::query_as(
        "SELECT sum(prompt_tokens)::bigint, sum(completion_tokens)::bigint
         FROM gateway_usage WHERE user_id = $1",
    )
    .bind(ananya.user().as_uuid())
    .fetch_one(lab.pool())
    .await?;
    let report = lab
        .call(
            &admin(),
            Method::GET,
            "/api/gateway/usage/report?bucket=month",
            None,
        )
        .await?;

    assert_eq!(report.status, StatusCode::OK, "{}", report.text);
    let report = report.json()?;
    assert_eq!(report["totals"]["requests"], 4);
    assert_eq!(report["totals"]["input_tokens"], input);
    assert_eq!(report["totals"]["output_tokens"], output);
    assert_eq!(output, 8);
    let sources: Vec<&str> = report["by_source"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["key"].as_str())
        .collect();
    assert_eq!(sources, ["chat", "playground"]);
    assert_eq!(report["by_source"][0]["label"], "Chat");
    assert_eq!(
        report["top_people"][0]["key"],
        ananya.user().as_uuid().to_string()
    );
    Ok(())
}

#[tokio::test]
async fn the_queue_panel_leaves_chat_out_of_the_classes() -> TestResult {
    let lab = lab(both_tiers()?).await?;
    let ananya = student();
    lab.ask(&ananya, &question("in the playground"), None)
        .await?;
    chat_page(&lab, ananya.user().as_uuid(), "on the chat page", 64).await?;
    lab.settled(ananya.user().as_uuid(), 2).await?;

    let usage = lab
        .call(&admin(), Method::GET, "/api/gateway/usage", None)
        .await?
        .json()?;

    assert_eq!(usage["classes"].as_array().map(Vec::len), Some(1));
    assert_eq!(usage["classes"][0]["priority"], "playground");
    assert_eq!(usage["classes"][0]["requests"], 1);
    Ok(())
}

#[tokio::test]
async fn class_usage_counts_chat_on_its_own_line() -> TestResult {
    let lab = lab(both_tiers()?.with_reply(["a", " b"])).await?;
    let ananya = student();
    lab.ask(&ananya, &question("from the playground"), None)
        .await?;
    chat_page(&lab, ananya.user().as_uuid(), "from the chat page", 64).await?;
    lab.sources(2).await?;

    let usage = lab
        .call(&admin(), Method::GET, "/api/gateway/usage", None)
        .await?;

    assert_eq!(usage.status, StatusCode::OK, "{}", usage.text);
    let usage = usage.json()?;
    assert_eq!(usage["chat"]["requests"], 1);
    assert_eq!(usage["chat"]["completion_tokens"], 2);
    assert_eq!(usage["classes"].as_array().map(Vec::len), Some(1));
    assert_eq!(usage["classes"][0]["priority"], "playground");
    Ok(())
}

#[tokio::test]
async fn the_playground_says_which_limits_apply() -> TestResult {
    let lab = lab(both_tiers()?).await?;
    lab.configure(|settings| settings["playground_caps"]["completion_tokens"] = json!(300))
        .await?;

    let limits = lab
        .call(
            &student(),
            Method::GET,
            "/api/gateway/playground-limits",
            None,
        )
        .await?;

    assert_eq!(limits.status, StatusCode::OK, "{}", limits.text);
    let limits = limits.json()?;
    assert_eq!(limits["caps"]["completion_tokens"], 300);
    assert_eq!(limits["personal"], false);
    Ok(())
}
