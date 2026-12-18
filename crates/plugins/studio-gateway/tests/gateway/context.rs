use std::num::NonZeroU32;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_ports::fakes::ScriptedInference;
use studio_ports::inference::{ChatMessage, ChatRequest, ModelId, Role, Thinking, Tier};
use studio_ports::metering::{MeteredChat, MeteringError};
use uuid::Uuid;

use crate::support::{Failure, Lab, MODEL, TestResult, admin, backend, lab_with, student};

const CONTEXT: u32 = 131_072;

async fn served(context: u32) -> Result<(Lab, Arc<ScriptedInference>), Failure> {
    let backend = Arc::new(
        backend()?.with_context_tokens(NonZeroU32::new(context).ok_or("context must be positive")?),
    );
    let lab = lab_with(backend.clone()).await?;
    Ok((lab, backend))
}

async fn caps(lab: &Lab, prompt: u32, answer: u32) -> Result<Value, Failure> {
    lab.configure(|settings| {
        for caps in ["lab_caps", "playground_caps"] {
            settings[caps] = json!({ "prompt_tokens": prompt, "completion_tokens": answer });
        }
    })
    .await
}

fn asking(estimated_tokens: usize) -> Value {
    json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": "x".repeat(estimated_tokens * 4) }],
        "stream": true
    })
}

fn sent_max_tokens(backend: &ScriptedInference) -> Option<u32> {
    backend
        .chats()
        .last()
        .map(|request| request.max_tokens.get())
}

#[tokio::test]
async fn caps_of_seventy_thousand_each_keep_the_full_answer_for_a_short_prompt() -> TestResult {
    let (lab, backend) = served(CONTEXT).await?;
    caps(&lab, 70_000, 70_000).await?;

    let reply = lab.ask(&student(), &asking(10), None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(reply.header("x-studio-max-tokens"), Some("70000"));
    assert_eq!(sent_max_tokens(&backend), Some(70_000));
    Ok(())
}

#[tokio::test]
async fn a_prompt_that_fills_a_cap_of_seventy_thousand_gets_an_answer_that_fits_the_context()
-> TestResult {
    let (lab, backend) = served(CONTEXT).await?;
    caps(&lab, 70_000, 70_000).await?;

    let reply = lab.ask(&student(), &asking(70_000), None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let sent = sent_max_tokens(&backend).ok_or("nothing reached the model")?;
    assert_eq!(sent, CONTEXT - 70_000 - 17_500 - 8);
    assert!(70_000 + sent <= CONTEXT);
    assert_eq!(
        reply.header("x-studio-max-tokens"),
        Some(sent.to_string().as_str())
    );
    Ok(())
}

#[tokio::test]
async fn a_prompt_near_the_context_gets_the_little_room_left() -> TestResult {
    let (lab, backend) = served(CONTEXT).await?;
    caps(&lab, CONTEXT, 70_000).await?;

    let reply = lab.ask(&student(), &asking(104_000), None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(
        sent_max_tokens(&backend),
        Some(CONTEXT - 104_000 - 26_000 - 8)
    );
    Ok(())
}

#[tokio::test]
async fn a_prompt_that_leaves_too_little_room_is_refused_before_it_reaches_the_model() -> TestResult
{
    let (lab, backend) = served(CONTEXT).await?;
    caps(&lab, CONTEXT, 70_000).await?;

    let reply = lab.ask(&student(), &asking(104_800), None).await?;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.text);
    let error = &reply.json()?["error"];
    assert_eq!(error["code"], "prompt_over_cap");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("131072 tokens the model reads at once"),
        "{message}"
    );
    assert_eq!(sent_max_tokens(&backend), None);
    Ok(())
}

#[tokio::test]
async fn the_chat_page_answer_is_shortened_to_fit_the_context() -> TestResult {
    let (lab, backend) = served(CONTEXT).await?;
    caps(&lab, 70_000, 70_000).await?;

    let answer = lab.meter.chat(&lab.state, metered(70_000, 70_000)?).await;

    assert!(answer.is_ok());
    assert_eq!(
        sent_max_tokens(&backend),
        Some(CONTEXT - 70_000 - 17_500 - 8)
    );
    Ok(())
}

#[tokio::test]
async fn the_chat_page_refuses_a_question_too_long_for_the_model_plainly() -> TestResult {
    let (lab, backend) = served(CONTEXT).await?;

    let refused = lab
        .meter
        .chat(&lab.state, metered(104_800, 4_096)?)
        .await
        .err();

    assert!(
        matches!(&refused, Some(MeteringError::PromptTooLong(message)) if message.contains("Shorten it")),
        "{refused:?}"
    );
    assert_eq!(sent_max_tokens(&backend), None);
    Ok(())
}

fn metered(estimated_tokens: usize, max: u32) -> Result<MeteredChat, Failure> {
    Ok(MeteredChat {
        user: Uuid::now_v7(),
        tier: Tier::Student,
        request: ChatRequest {
            model: ModelId::new(MODEL)?,
            messages: vec![ChatMessage {
                role: Role::User,
                content: "x".repeat(estimated_tokens * 4),
                images: Vec::new(),
            }],
            max_tokens: NonZeroU32::new(max).ok_or("max must be positive")?,
            thinking: Thinking::Off,
            user: None,
        },
    })
}

#[tokio::test]
async fn the_settings_name_the_model_context_and_warn_when_both_caps_exceed_it() -> TestResult {
    let (lab, _) = served(CONTEXT).await?;

    let saved = caps(&lab, 70_000, 70_000).await?;
    let read = lab
        .call(&admin(), Method::GET, "/api/gateway/settings", None)
        .await?
        .json()?;

    for settings in [&saved, &read] {
        assert_eq!(
            settings["model_context"],
            json!({ "model": MODEL, "tokens": CONTEXT })
        );
        for name in ["lab", "playground"] {
            let warning = settings[format!("{name}_caps_warning")]
                .as_str()
                .unwrap_or_default();
            assert!(
                warning.starts_with(&format!(
                    "The {name} prompt cap (70000) and answer cap (70000) add up to 140000 tokens, more than the 131072 tokens {MODEL} reads at once."
                )),
                "{warning}"
            );
            assert!(warning.contains("at most about 43564 tokens"), "{warning}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn caps_that_fit_the_model_context_bring_no_warning() -> TestResult {
    let (lab, _) = served(CONTEXT).await?;

    let saved = caps(&lab, 32_768, 8_192).await?;

    assert_eq!(saved["model_context"]["tokens"], CONTEXT);
    assert_eq!(saved["lab_caps_warning"], Value::Null);
    assert_eq!(saved["playground_caps_warning"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn settings_still_load_and_warn_of_nothing_when_the_model_context_is_unknown() -> TestResult {
    let lab = lab_with(Arc::new(backend()?)).await?;

    let saved = caps(&lab, 70_000, 70_000).await?;

    assert_eq!(saved["model_context"], Value::Null);
    assert_eq!(saved["lab_caps_warning"], Value::Null);
    Ok(())
}
