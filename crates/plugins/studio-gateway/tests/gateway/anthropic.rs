use std::num::NonZeroU32;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use studio_gateway::{MAX_IMAGES, MAX_TOOLS};
use studio_plugin::Caller;
use studio_ports::fakes::ScriptedInference;
use studio_ports::inference::{Thinking, ToolCall, ToolChatMessage, ToolChoice};

use crate::attachments::{DOCX, PDF, PNG, docx, pdf};
use crate::support::{Failure, Lab, MODEL, Reply, TestResult, admin, backend, lab_with, request};

const MESSAGES: &str = "/api/gateway/v1/messages";
const COUNT: &str = "/api/gateway/v1/messages/count_tokens";
const MODELS: &str = "/api/gateway/v1/models";
const CHAT: &str = "/api/gateway/v1/chat/completions";
const READ_ARGUMENTS: &str = r#"{"path": "README.md"}"#;

#[derive(Clone, Copy)]
enum By {
    ApiKey,
    Bearer,
}

async fn gateway(backend: ScriptedInference) -> Result<(Lab, Arc<ScriptedInference>), Failure> {
    let backend = Arc::new(backend);
    let lab = lab_with(backend.clone()).await?;
    lab.configure(|settings| {
        settings["playground_caps"] = json!({ "prompt_tokens": 60_000, "completion_tokens": 512 });
    })
    .await?;
    Ok((lab, backend))
}

async fn holder(lab: &Lab) -> Result<(Caller, String), Failure> {
    let ananya = lab.enrolled_student().await?;
    let secret = lab.key_secret(&ananya).await?;
    Ok((ananya, secret))
}

fn keyed(
    by: By,
    secret: &str,
    method: Method,
    uri: &str,
    body: Option<&Value>,
) -> Result<Request<Body>, Failure> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("anthropic-version", "2023-06-01")
        .header("anthropic-beta", "interleaved-thinking-2025-05-14");
    let builder = match by {
        By::ApiKey => builder.header("x-api-key", secret),
        By::Bearer => builder.header(header::AUTHORIZATION, format!("Bearer {secret}")),
    };
    Ok(match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(body)?))?,
        None => builder.body(Body::empty())?,
    })
}

async fn send(lab: &Lab, secret: &str, body: &Value) -> Result<Reply, Failure> {
    lab.send(keyed(
        By::ApiKey,
        secret,
        Method::POST,
        MESSAGES,
        Some(body),
    )?)
    .await
}

fn asking(text: &str, stream: bool) -> Value {
    json!({
        "model": MODEL,
        "max_tokens": 256,
        "system": [{ "type": "text", "text": "You are a coding agent." }],
        "messages": [{ "role": "user", "content": text }],
        "metadata": { "user_id": "laptop" },
        "stream": stream
    })
}

fn with(mut body: Value, extra: &Value) -> Value {
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        body.extend(extra.clone());
    }
    body
}

fn tools() -> Value {
    json!([
        {
            "name": "read_file",
            "description": "Reads a file from the project.",
            "input_schema": { "type": "object", "properties": { "path": { "type": "string" } } }
        },
        {
            "name": "list_files",
            "input_schema": { "type": "object", "properties": { "directory": { "type": "string" } } }
        }
    ])
}

fn read_call() -> ToolCall {
    ToolCall {
        id: "call-read-1".to_owned(),
        name: "read_file".to_owned(),
        arguments: READ_ARGUMENTS.to_owned(),
    }
}

fn sse(reply: &Reply) -> Result<Vec<(String, Value)>, Failure> {
    let mut events = Vec::new();
    let mut name = String::new();
    for line in reply.text.lines() {
        if let Some(event) = line.strip_prefix("event:") {
            event.trim().clone_into(&mut name);
        } else if let Some(data) = line.strip_prefix("data:") {
            events.push((
                std::mem::take(&mut name),
                serde_json::from_str(data.trim())?,
            ));
        }
    }
    Ok(events)
}

fn names(events: &[(String, Value)]) -> Vec<&str> {
    events.iter().map(|(name, _)| name.as_str()).collect()
}

fn deltas(events: &[(String, Value)], kind: &str, field: &str) -> String {
    events
        .iter()
        .filter(|(_, data)| data["delta"]["type"] == kind)
        .filter_map(|(_, data)| data["delta"][field].as_str())
        .collect()
}

fn error_of(reply: &Reply) -> Result<(String, String), Failure> {
    let body = reply.json()?;
    assert_eq!(body["type"], "error", "{}", reply.text);
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    Ok((
        text(&body["error"]["type"]),
        text(&body["error"]["message"]),
    ))
}

fn openai_message(reply: &Reply) -> Result<String, Failure> {
    Ok(reply.json()?["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned())
}

fn encoded(kind: &str, bytes: &[u8]) -> Value {
    json!({ "type": "base64", "media_type": kind, "data": STANDARD.encode(bytes) })
}

fn sent_content(backend: &ScriptedInference) -> Result<String, Failure> {
    let sent = backend.chats();
    let last = sent
        .last()
        .and_then(|request| request.messages.last())
        .ok_or("nothing reached the model")?;
    Ok(last.content.clone())
}

#[tokio::test]
async fn a_text_turn_answers_in_the_messages_shape_with_the_key_in_either_header() -> TestResult {
    let (lab, backend) = gateway(backend()?.with_reply(["Hello", " there."])).await?;
    let (_, secret) = holder(&lab).await?;

    for by in [By::ApiKey, By::Bearer] {
        let body = asking("Hi", false);
        let reply = lab
            .send(keyed(by, &secret, Method::POST, MESSAGES, Some(&body))?)
            .await?;

        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
        let body = reply.json()?;
        assert!(
            body["id"].as_str().is_some_and(|id| id.starts_with("msg_")),
            "{body}"
        );
        assert_eq!(body["type"], "message");
        assert_eq!(body["role"], "assistant");
        assert_eq!(body["model"], MODEL);
        assert_eq!(
            body["content"],
            json!([{ "type": "text", "text": "Hello there." }])
        );
        assert_eq!(body["stop_reason"], "end_turn");
        assert_eq!(body["stop_sequence"], Value::Null);
        assert_eq!(body["usage"]["output_tokens"], 2);
        assert!(body["usage"]["input_tokens"].as_u64() > Some(0), "{body}");
    }
    let sent = backend.chats();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].messages[0].content, "You are a coding agent.");
    assert_eq!(sent[0].messages[1].content, "Hi");
    assert_eq!(sent[0].thinking, Thinking::Off);
    Ok(())
}

#[tokio::test]
async fn a_streamed_text_turn_sends_the_messages_events_in_order() -> TestResult {
    let (lab, _) = gateway(backend()?.with_reply(["Hello", " there."])).await?;
    let (_, secret) = holder(&lab).await?;

    let reply = send(&lab, &secret, &asking("Hi", true)).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(reply.header("content-type"), Some("text/event-stream"));
    let events = sse(&reply)?;
    assert_eq!(
        names(&events),
        [
            "message_start",
            "ping",
            "content_block_start",
            "content_block_delta",
            "content_block_delta",
            "content_block_stop",
            "message_delta",
            "message_stop"
        ]
    );
    for (name, data) in &events {
        assert_eq!(data["type"], name.as_str());
    }
    let start = &events[0].1["message"];
    assert_eq!(start["type"], "message");
    assert_eq!(start["role"], "assistant");
    assert_eq!(start["content"], json!([]));
    assert_eq!(
        events[2].1["content_block"],
        json!({ "type": "text", "text": "" })
    );
    assert_eq!(deltas(&events, "text_delta", "text"), "Hello there.");
    let ended = &events[6].1;
    assert_eq!(ended["delta"]["stop_reason"], "end_turn");
    assert_eq!(ended["usage"]["output_tokens"], 2);
    Ok(())
}

#[tokio::test]
async fn a_tool_use_round_trip_reaches_the_model_and_comes_back_as_tool_use_blocks() -> TestResult {
    let (lab, backend) = gateway(
        backend()?
            .with_tool_calls([read_call()])
            .with_reply(["It", " is", " a", " studio."]),
    )
    .await?;
    let (_, secret) = holder(&lab).await?;
    let asked = with(
        asking("Read the README.", false),
        &json!({ "tools": tools() }),
    );

    let called = send(&lab, &secret, &asked).await?;

    assert_eq!(called.status, StatusCode::OK, "{}", called.text);
    let body = called.json()?;
    assert_eq!(body["stop_reason"], "tool_use");
    assert_eq!(
        body["content"],
        json!([{
            "type": "tool_use",
            "id": "call-read-1",
            "name": "read_file",
            "input": { "path": "README.md" }
        }])
    );
    let history = json!({
        "tools": tools(),
        "messages": [
            { "role": "user", "content": "Read the README." },
            { "role": "assistant", "content": [
                { "type": "thinking", "thinking": "I should look.", "signature": "" },
                { "type": "text", "text": "Reading it." },
                { "type": "tool_use", "id": "call-read-1", "name": "read_file", "input": { "path": "README.md" } }
            ] },
            { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "call-read-1", "content": [
                    { "type": "text", "text": "# REVA AI Studio" },
                    { "type": "text", "text": "A studio for classes." }
                ] }
            ] }
        ]
    });
    let answered = send(&lab, &secret, &with(asking("", false), &history)).await?;

    assert_eq!(answered.status, StatusCode::OK, "{}", answered.text);
    let answer = answered.json()?;
    assert_eq!(answer["content"][0]["text"], "It is a studio.");
    assert_eq!(answer["stop_reason"], "end_turn");
    let sent = backend.tool_chats();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].tools.len(), 2);
    assert_eq!(sent[0].tools[0].name, "read_file");
    assert_eq!(
        sent[0].tools[0].description.as_deref(),
        Some("Reads a file from the project.")
    );
    let schema: Value =
        serde_json::from_str(sent[0].tools[0].parameters.as_deref().unwrap_or("null"))?;
    assert_eq!(schema["properties"]["path"]["type"], "string");
    assert_eq!(sent[0].tool_choice, None);
    let messages = &sent[1].messages;
    assert_eq!(messages.len(), 4, "{messages:?}");
    let ToolChatMessage::Calls { content, calls } = &messages[2] else {
        return Err(format!("the assistant turn did not arrive as calls: {messages:?}").into());
    };
    assert_eq!(content, "Reading it.");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id, "call-read-1");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].arguments)?,
        json!({ "path": "README.md" })
    );
    let ToolChatMessage::Result { call_id, content } = &messages[3] else {
        return Err(format!("the tool result did not reach the model: {messages:?}").into());
    };
    assert_eq!(call_id, "call-read-1");
    assert!(content.contains("# REVA AI Studio"), "{content}");
    assert!(content.contains("A studio for classes."), "{content}");
    Ok(())
}

#[tokio::test]
async fn a_failed_tool_result_reaches_the_model_marked_as_an_error() -> TestResult {
    let (lab, backend) = gateway(backend()?.with_reply(["Sorry."])).await?;
    let (_, secret) = holder(&lab).await?;
    let body = with(
        asking("", false),
        &json!({
            "tools": tools(),
            "messages": [
                { "role": "user", "content": "Read it." },
                { "role": "assistant", "content": [
                    { "type": "tool_use", "id": "toolu_1", "name": "read_file", "input": { "path": "gone.md" } }
                ] },
                { "role": "user", "content": [
                    { "type": "tool_result", "tool_use_id": "toolu_1", "is_error": true, "content": "No such file." }
                ] }
            ]
        }),
    );

    let reply = send(&lab, &secret, &body).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let sent = backend.tool_chats();
    assert_eq!(
        sent[0].messages.last(),
        Some(&ToolChatMessage::Result {
            call_id: "toolu_1".to_owned(),
            content: "Error: No such file.".to_owned(),
        })
    );
    Ok(())
}

#[tokio::test]
async fn a_streamed_tool_use_arrives_as_input_json_deltas_that_join_into_the_input() -> TestResult {
    let (lab, _) = gateway(backend()?.with_tool_calls([read_call()])).await?;
    let (_, secret) = holder(&lab).await?;
    let asked = with(
        asking("Read the README.", true),
        &json!({ "tools": tools() }),
    );

    let reply = send(&lab, &secret, &asked).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let events = sse(&reply)?;
    let shown = names(&events);
    assert_eq!(shown[..3], ["message_start", "ping", "content_block_start"]);
    assert_eq!(
        shown[shown.len() - 3..],
        ["content_block_stop", "message_delta", "message_stop"]
    );
    assert_eq!(
        events[2].1["content_block"],
        json!({ "type": "tool_use", "id": "call-read-1", "name": "read_file", "input": {} })
    );
    let pieces = events
        .iter()
        .filter(|(_, data)| data["delta"]["type"] == "input_json_delta")
        .count();
    assert!(pieces > 1, "{}", reply.text);
    let joined = deltas(&events, "input_json_delta", "partial_json");
    assert_eq!(
        serde_json::from_str::<Value>(&joined)?,
        json!({ "path": "README.md" })
    );
    assert_eq!(
        events[events.len() - 2].1["delta"]["stop_reason"],
        "tool_use"
    );
    Ok(())
}

#[tokio::test]
async fn each_tool_choice_reaches_the_model_in_its_openai_form() -> TestResult {
    let (lab, backend) = gateway(backend()?.with_tool_calls([read_call()])).await?;
    let (_, secret) = holder(&lab).await?;

    for choice in [
        json!({ "type": "auto" }),
        json!({ "type": "any" }),
        json!({ "type": "tool", "name": "list_files" }),
        json!({ "type": "none" }),
        json!({ "type": "auto", "disable_parallel_tool_use": true }),
    ] {
        let body = with(
            asking("Look around.", false),
            &json!({ "tools": tools(), "tool_choice": choice }),
        );
        let reply = send(&lab, &secret, &body).await?;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    }
    let without_tools = with(
        asking("Look.", false),
        &json!({ "tool_choice": { "type": "any" } }),
    );
    let refused = send(&lab, &secret, &without_tools).await?;

    let sent = backend.tool_chats();
    let choices: Vec<Option<ToolChoice>> = sent
        .iter()
        .map(|request| request.tool_choice.clone())
        .collect();
    assert_eq!(
        choices,
        [
            Some(ToolChoice::Auto),
            Some(ToolChoice::Required),
            Some(ToolChoice::Function("list_files".to_owned())),
            Some(ToolChoice::None),
            Some(ToolChoice::Auto),
        ]
    );
    assert_eq!(sent[0].parallel_tool_calls, None);
    assert_eq!(sent[4].parallel_tool_calls, Some(false));
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text);
    assert_eq!(error_of(&refused)?.0, "invalid_request_error");
    Ok(())
}

#[tokio::test]
async fn sampling_choices_and_stop_sequences_reach_the_model_and_the_stop_is_named() -> TestResult {
    let (lab, backend) = gateway(backend()?.with_reply(["One", " two", " END", " three"])).await?;
    let (_, secret) = holder(&lab).await?;
    let body = with(
        asking("Count.", false),
        &json!({ "temperature": 0.3, "top_p": 0.9, "top_k": 20, "stop_sequences": ["END"] }),
    );

    let reply = send(&lab, &secret, &body).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let answer = reply.json()?;
    assert_eq!(answer["content"][0]["text"], "One two");
    assert_eq!(answer["stop_reason"], "stop_sequence");
    assert_eq!(answer["stop_sequence"], "END");
    let sampling = &backend.tool_chats()[0].sampling;
    assert_eq!(sampling.temperature, Some(0.3));
    assert_eq!(sampling.top_p, Some(0.9));
    assert_eq!(sampling.top_k, Some(20));
    assert_eq!(sampling.stop, ["END"]);
    Ok(())
}

#[tokio::test]
async fn an_answer_cut_by_max_tokens_says_so() -> TestResult {
    let (lab, _) = gateway(backend()?.with_reply(["a", "b", "c", "d"])).await?;
    let (_, secret) = holder(&lab).await?;

    let reply = send(
        &lab,
        &secret,
        &with(asking("Go.", false), &json!({ "max_tokens": 2 })),
    )
    .await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let answer = reply.json()?;
    assert_eq!(answer["stop_reason"], "max_tokens");
    assert_eq!(answer["usage"]["output_tokens"], 2);
    Ok(())
}

#[tokio::test]
async fn thinking_turned_on_comes_back_as_a_thinking_block_and_turned_off_leaves_none() -> TestResult
{
    let (lab, backend) = gateway(
        backend()?
            .with_reasoning(["Two plus", " two."])
            .with_reply(["Four."]),
    )
    .await?;
    let (_, secret) = holder(&lab).await?;
    let on = json!({ "thinking": { "type": "enabled", "budget_tokens": 1024 } });
    let off = json!({ "thinking": { "type": "disabled" } });

    let thought = send(&lab, &secret, &with(asking("2+2?", false), &on)).await?;
    let streamed = send(&lab, &secret, &with(asking("2+2?", true), &on)).await?;
    let plain = send(&lab, &secret, &with(asking("2+2?", false), &off)).await?;

    assert_eq!(thought.status, StatusCode::OK, "{}", thought.text);
    assert_eq!(
        thought.json()?["content"],
        json!([
            { "type": "thinking", "thinking": "Two plus two.", "signature": "" },
            { "type": "text", "text": "Four." }
        ])
    );
    let sent = backend.tool_chats();
    assert_eq!(sent[0].thinking, Thinking::On);
    assert_eq!(sent[0].sampling.thinking_budget, NonZeroU32::new(1024));
    let events = sse(&streamed)?;
    let blocks: Vec<&Value> = events
        .iter()
        .filter(|(name, _)| name == "content_block_start")
        .map(|(_, data)| &data["content_block"]["type"])
        .collect();
    assert_eq!(blocks, [&json!("thinking"), &json!("text")]);
    assert_eq!(
        deltas(&events, "thinking_delta", "thinking"),
        "Two plus two."
    );
    assert_eq!(deltas(&events, "text_delta", "text"), "Four.");
    assert_eq!(plain.status, StatusCode::OK, "{}", plain.text);
    assert_eq!(
        plain.json()?["content"],
        json!([{ "type": "text", "text": "Four." }])
    );
    assert_eq!(backend.chats()[0].thinking, Thinking::Off);
    Ok(())
}

#[tokio::test]
async fn an_image_reaches_the_model_and_an_image_link_is_refused() -> TestResult {
    let (lab, backend) = gateway(backend()?.with_reply(["A dot."])).await?;
    let (_, secret) = holder(&lab).await?;
    let asked = |source: Value| {
        with(
            asking("", false),
            &json!({ "messages": [{ "role": "user", "content": [
                { "type": "text", "text": "What is this?" },
                { "type": "image", "source": source }
            ] }] }),
        )
    };
    let link = json!({ "type": "url", "url": "http://169.254.169.254/latest" });

    let seen = send(&lab, &secret, &asked(encoded("image/png", PNG))).await?;
    let linked = send(&lab, &secret, &asked(link)).await?;

    assert_eq!(seen.status, StatusCode::OK, "{}", seen.text);
    let sent = backend.chats();
    assert_eq!(sent.len(), 1);
    let last = sent[0].messages.last().ok_or("nothing reached the model")?;
    assert_eq!(last.content, "What is this?");
    assert_eq!(
        last.images,
        [format!("data:image/png;base64,{}", STANDARD.encode(PNG))]
    );
    assert_eq!(linked.status, StatusCode::BAD_REQUEST, "{}", linked.text);
    let (kind, message) = error_of(&linked)?;
    assert_eq!(kind, "invalid_request_error");
    assert!(message.contains("does not fetch links"), "{message}");
    Ok(())
}

#[tokio::test]
async fn a_pdf_a_word_file_and_a_text_document_reach_the_model_as_text() -> TestResult {
    let (lab, backend) = gateway(backend()?.with_reply(["Read."])).await?;
    let (_, secret) = holder(&lab).await?;
    let written = pdf(Some("Stress is proportional to strain."))?;
    let body = with(
        asking("", false),
        &json!({ "messages": [{ "role": "user", "content": [
            { "type": "document", "title": "week3.pdf", "source": encoded(PDF, &written) },
            { "type": "document", "title": "record.docx", "source": encoded(DOCX, &docx(&[])?) },
            { "type": "document", "title": "notes", "source": { "type": "text", "media_type": "text/plain", "data": "Ohm's law." } },
            { "type": "text", "text": "Summarise these." }
        ] }] }),
    );

    let reply = send(&lab, &secret, &body).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let content = sent_content(&backend)?;
    for expected in [
        "Attached file \"week3.pdf\" (PDF).",
        "Stress is proportional to strain.",
        "Attached file \"record.docx\" (Word document).",
        "Kirchhoff's current law holds at every node.",
        "Document \"notes\":\nOhm's law.",
        "Summarise these.",
    ] {
        assert!(
            content.contains(expected),
            "{expected:?} is not in {content}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn the_image_and_tool_caps_refuse_the_same_requests_as_on_the_openai_route() -> TestResult {
    let (lab, backend) = gateway(backend()?).await?;
    let (_, secret) = holder(&lab).await?;
    let picture = json!({ "type": "image", "source": encoded("image/png", PNG) });
    let url = format!("data:image/png;base64,{}", STANDARD.encode(PNG));
    let linked = json!({ "type": "image_url", "image_url": { "url": url } });
    lab.state.features.set(&MAX_IMAGES, &json!(2))?;
    lab.state.features.set(&MAX_TOOLS, &json!(2))?;
    let many = 3;
    let anthropic_images = with(
        asking("", false),
        &json!({ "messages": [{ "role": "user", "content": vec![picture; many] }] }),
    );
    let openai_images = json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": vec![linked; many] }]
    });
    let anthropic_tools: Vec<Value> = (0..3)
        .map(|n| json!({ "name": format!("tool_{n}"), "input_schema": { "type": "object" } }))
        .collect();
    let openai_tools: Vec<Value> = (0..3)
        .map(|n| json!({ "type": "function", "function": { "name": format!("tool_{n}") } }))
        .collect();
    let openai_tooled = json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": "Hi" }],
        "tools": openai_tools
    });
    let anthropic_tooled = with(asking("Hi", false), &json!({ "tools": anthropic_tools }));

    let images = send(&lab, &secret, &anthropic_images).await?;
    let openai_refused_images = lab
        .with_key(&secret, Method::POST, CHAT, Some(&openai_images))
        .await?;
    let tooled = send(&lab, &secret, &anthropic_tooled).await?;
    let openai_refused_tools = lab
        .with_key(&secret, Method::POST, CHAT, Some(&openai_tooled))
        .await?;

    for reply in [
        &images,
        &openai_refused_images,
        &tooled,
        &openai_refused_tools,
    ] {
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.text);
    }
    let (kind, message) = error_of(&images)?;
    assert_eq!(kind, "invalid_request_error");
    assert_eq!(message, openai_message(&openai_refused_images)?);
    assert_eq!(error_of(&tooled)?.1, openai_message(&openai_refused_tools)?);
    assert_eq!(backend.chats().len() + backend.tool_chats().len(), 0);
    Ok(())
}

#[tokio::test]
async fn the_key_rate_limit_counts_both_apis_together_and_refuses_in_the_anthropic_shape()
-> TestResult {
    let (lab, _) = gateway(backend()?.with_reply(["Hi."])).await?;
    let settings = "/api/gateway/access-keys/settings";
    let mut rules = lab
        .call(&admin(), Method::GET, settings, None)
        .await?
        .json()?;
    rules["requests_per_minute"] = json!(2);
    let saved = lab
        .call(&admin(), Method::PUT, settings, Some(&rules))
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    let (_, secret) = holder(&lab).await?;
    let openai_question =
        json!({ "model": MODEL, "messages": [{ "role": "user", "content": "Hi" }] });

    let openai = lab
        .with_key(&secret, Method::POST, CHAT, Some(&openai_question))
        .await?;
    let second = send(&lab, &secret, &asking("Hi", false)).await?;
    let third = send(&lab, &secret, &asking("Hi", true)).await?;

    assert_eq!(openai.status, StatusCode::OK, "{}", openai.text);
    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    assert_eq!(
        third.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        third.text
    );
    let (kind, message) = error_of(&third)?;
    assert_eq!(kind, "rate_limit_error");
    assert!(
        message.contains("2 requests in the last minute"),
        "{message}"
    );
    assert!(third.header("retry-after").is_some(), "{:?}", third.headers);
    Ok(())
}

#[tokio::test]
async fn a_lab_token_cannot_use_tools_on_the_messages_route_but_still_chats() -> TestResult {
    let (lab, backend) = gateway(
        backend()?
            .with_tool_calls([read_call()])
            .with_reply(["Hi."]),
    )
    .await?;
    let ananya = lab.enrolled_student().await?;
    let token = lab.mint(&ananya, "g09-class").await?;
    let with_tools = with(
        asking("Read the README.", false),
        &json!({ "tools": tools() }),
    );
    let plain_question = asking("Hi", false);

    let refused = lab
        .send(request(
            &ananya,
            Method::POST,
            MESSAGES,
            Some(&with_tools),
            Some(&token),
        )?)
        .await?;
    let plain = lab
        .send(request(
            &ananya,
            Method::POST,
            MESSAGES,
            Some(&plain_question),
            Some(&token),
        )?)
        .await?;

    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    let (kind, message) = error_of(&refused)?;
    assert_eq!(kind, "permission_error");
    assert!(message.contains("personal access key"), "{message}");
    assert_eq!(plain.status, StatusCode::OK, "{}", plain.text);
    assert_eq!(backend.tool_chats().len(), 0);
    let rows = lab.usage_rows(1).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].lab_id.as_deref(), Some("g09-class"));
    Ok(())
}

#[tokio::test]
async fn every_refusal_is_in_the_anthropic_error_shape() -> TestResult {
    let (lab, _) = gateway(backend()?.with_reply(["Hi."])).await?;
    let (_, secret) = holder(&lab).await?;
    let unsigned = Request::builder()
        .method(Method::POST)
        .uri(MESSAGES)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&asking("Hi", false))?))?;
    let changed = |extra: Value| with(asking("Hi", false), &extra);
    let server_tool = json!({ "tools": [{ "type": "web_search_20250305", "name": "web_search" }] });
    let mcp = json!({ "mcp_servers": [{ "type": "url", "url": "https://example.com/mcp", "name": "x" }] });
    let bodiless = keyed(By::ApiKey, &secret, Method::POST, MESSAGES, None)?;

    let cases = [
        (
            lab.send(unsigned).await?,
            StatusCode::UNAUTHORIZED,
            "authentication_error",
        ),
        (
            send(&lab, "rk_not-a-key", &asking("Hi", false)).await?,
            StatusCode::UNAUTHORIZED,
            "authentication_error",
        ),
        (
            lab.send(bodiless).await?,
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
        ),
        (
            send(&lab, &secret, &changed(json!({ "messages": "Hi" }))).await?,
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
        ),
        (
            send(&lab, &secret, &changed(json!({ "model": "retired-model" }))).await?,
            StatusCode::NOT_FOUND,
            "not_found_error",
        ),
        (
            send(&lab, &secret, &changed(server_tool)).await?,
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
        ),
        (
            send(&lab, &secret, &changed(mcp)).await?,
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
        ),
    ];

    for (reply, status, kind) in &cases {
        assert_eq!(reply.status, *status, "{}", reply.text);
        let (seen, message) = error_of(reply)?;
        assert_eq!(seen, *kind, "{}", reply.text);
        assert_ne!(message, "", "{}", reply.text);
    }
    let (_, unsigned_message) = error_of(&cases[0].0)?;
    assert!(unsigned_message.contains("x-api-key"), "{unsigned_message}");
    Ok(())
}

#[tokio::test]
async fn usage_on_the_messages_route_is_metered_to_the_key() -> TestResult {
    let (lab, _) = gateway(backend()?.with_reply(["One", " two", " three"])).await?;
    let (ananya, secret) = holder(&lab).await?;

    let collected = send(&lab, &secret, &asking("Count.", false)).await?;
    let streamed = send(&lab, &secret, &asking("Count.", true)).await?;

    assert_eq!(collected.status, StatusCode::OK, "{}", collected.text);
    assert_eq!(streamed.status, StatusCode::OK, "{}", streamed.text);
    let key = lab
        .call(&ananya, Method::GET, "/api/gateway/access-keys", None)
        .await?
        .json()?["keys"][0]["id"]
        .as_str()
        .map(str::to_owned);
    let rows = lab.sources(2).await?;
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert_eq!(row.user_id, ananya.user().as_uuid());
        assert_eq!(row.source, "api_key");
        assert_eq!(row.access_key_id.map(|id| id.to_string()), key);
        assert_eq!(row.outcome, "completed");
        assert_eq!(row.completion_tokens, 3);
        assert!(row.prompt_tokens > 0, "{row:?}");
    }
    Ok(())
}

#[tokio::test]
async fn token_counting_and_the_model_list_answer_in_the_anthropic_shape() -> TestResult {
    let (lab, backend) = gateway(backend()?).await?;
    let (_, secret) = holder(&lab).await?;
    let tooled = with(
        asking("How many tokens is this question?", false),
        &json!({ "tools": tools() }),
    );
    let bare = asking("How many tokens is this question?", false);

    let counted = lab
        .send(keyed(
            By::ApiKey,
            &secret,
            Method::POST,
            COUNT,
            Some(&tooled),
        )?)
        .await?;
    let counted_bare = lab
        .send(keyed(
            By::ApiKey,
            &secret,
            Method::POST,
            COUNT,
            Some(&bare),
        )?)
        .await?;
    let listed = lab
        .send(keyed(By::ApiKey, &secret, Method::GET, MODELS, None)?)
        .await?;

    assert_eq!(counted.status, StatusCode::OK, "{}", counted.text);
    assert_eq!(counted_bare.status, StatusCode::OK, "{}", counted_bare.text);
    let with_tools = counted.json()?["input_tokens"].as_u64().unwrap_or_default();
    let without = counted_bare.json()?["input_tokens"]
        .as_u64()
        .unwrap_or_default();
    assert!(without > 0, "{}", counted_bare.text);
    assert!(
        with_tools > without,
        "{} {}",
        counted.text,
        counted_bare.text
    );
    assert_eq!(backend.chats().len() + backend.tool_chats().len(), 0);
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    let models = listed.json()?;
    assert_eq!(models["has_more"], false);
    assert_eq!(models["object"], "list");
    let first = &models["data"][0];
    assert_eq!(first["type"], "model");
    assert_eq!(first["object"], "model");
    assert_eq!(first["id"], models["first_id"]);
    assert!(first["display_name"].is_string(), "{first}");
    assert!(first["created_at"].is_string(), "{first}");
    Ok(())
}
