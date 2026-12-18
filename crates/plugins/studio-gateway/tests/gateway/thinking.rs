use std::sync::Arc;

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::support::{Lab, MODEL, TestResult, lab_with, student};
use crate::vllm::{MockRouter, started};

async fn cluster() -> Result<(Lab, MockRouter), crate::support::Failure> {
    let (mock, router) = started(|_| {}).await?;
    let lab = lab_with(Arc::new(router)).await?;
    Ok((lab, mock))
}

fn asking(extra: &Value) -> Value {
    let mut body = json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": "Say hi." }],
        "max_tokens": 8
    });
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        body.extend(extra.clone());
    }
    body
}

async fn sent_kwargs(
    lab: &Lab,
    mock: &MockRouter,
    extra: &Value,
) -> Result<Value, crate::support::Failure> {
    let reply = lab.ask(&student(), &asking(extra), None).await?;
    if reply.status != StatusCode::OK {
        return Err(format!("{}: {}", reply.status, reply.text).into());
    }
    let bodies = mock.chat_bodies();
    let raw = bodies.last().ok_or("no chat request reached the router")?;
    let sent: Value = serde_json::from_str(raw)?;
    Ok(sent
        .get("chat_template_kwargs")
        .cloned()
        .unwrap_or(Value::Null))
}

#[tokio::test]
async fn an_api_client_can_turn_thinking_off_and_on_with_chat_template_kwargs() -> TestResult {
    let (lab, mock) = cluster().await?;

    let off = sent_kwargs(
        &lab,
        &mock,
        &json!({ "chat_template_kwargs": { "enable_thinking": false } }),
    )
    .await?;
    let on = sent_kwargs(
        &lab,
        &mock,
        &json!({ "chat_template_kwargs": { "enable_thinking": true } }),
    )
    .await?;
    let unsaid = sent_kwargs(&lab, &mock, &json!({})).await?;
    let null = sent_kwargs(&lab, &mock, &json!({ "chat_template_kwargs": null })).await?;

    assert_eq!(off, json!({ "enable_thinking": false }));
    assert_eq!(on, json!({ "enable_thinking": true }));
    assert_eq!(unsaid, Value::Null);
    assert_eq!(null, Value::Null);
    Ok(())
}

#[tokio::test]
async fn only_enable_thinking_is_passed_on_from_the_template_kwargs() -> TestResult {
    let (lab, mock) = cluster().await?;

    let sent = sent_kwargs(
        &lab,
        &mock,
        &json!({ "chat_template_kwargs": {
            "enable_thinking": false,
            "add_generation_prompt": false,
            "tools_in_user_message": true,
            "documents": [{ "text": "secret" }]
        } }),
    )
    .await?;
    let others_only = sent_kwargs(
        &lab,
        &mock,
        &json!({ "chat_template_kwargs": { "add_generation_prompt": false } }),
    )
    .await?;

    assert_eq!(sent, json!({ "enable_thinking": false }));
    assert_eq!(others_only, Value::Null);
    Ok(())
}

#[tokio::test]
async fn a_top_level_enable_thinking_is_read_the_same_way() -> TestResult {
    let (lab, mock) = cluster().await?;

    let off = sent_kwargs(&lab, &mock, &json!({ "enable_thinking": false })).await?;
    let agreeing = sent_kwargs(
        &lab,
        &mock,
        &json!({ "enable_thinking": true, "chat_template_kwargs": { "enable_thinking": true } }),
    )
    .await?;
    let disagreeing = lab
        .ask(
            &student(),
            &asking(&json!({
                "enable_thinking": true,
                "chat_template_kwargs": { "enable_thinking": false }
            })),
            None,
        )
        .await?;

    assert_eq!(off, json!({ "enable_thinking": false }));
    assert_eq!(agreeing, json!({ "enable_thinking": true }));
    assert_eq!(
        disagreeing.status,
        StatusCode::BAD_REQUEST,
        "{}",
        disagreeing.text
    );
    assert!(
        disagreeing.text.contains("disagree"),
        "{}",
        disagreeing.text
    );
    Ok(())
}

#[tokio::test]
async fn thinking_off_reaches_the_model_with_tools_too() -> TestResult {
    let (lab, mock) = cluster().await?;

    let sent = sent_kwargs(
        &lab,
        &mock,
        &json!({
            "chat_template_kwargs": { "enable_thinking": false },
            "tools": [{ "type": "function", "function": { "name": "bash" } }]
        }),
    )
    .await?;

    assert_eq!(sent, json!({ "enable_thinking": false }));
    let bodies = mock.chat_bodies();
    let last: Value = serde_json::from_str(bodies.last().ok_or("no chat")?)?;
    assert_eq!(last["tools"][0]["function"]["name"], "bash");
    Ok(())
}
