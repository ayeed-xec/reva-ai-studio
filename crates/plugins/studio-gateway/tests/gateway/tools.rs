use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use studio_gateway::{Gateway, MAX_MESSAGES, MAX_TOOL_SCHEMA_KIB, MAX_TOOLS, VIEW_OWN_USAGE};
use studio_plugin::{Caller, Plugin, PolicyKind, UserId};
use studio_ports::fakes::ScriptedInference;
use studio_ports::inference::{
    ChatMessage, Role, Sampling, Thinking, ToolCall, ToolChatMessage, ToolChatRequest, ToolChoice,
    ToolDefinition,
};
use uuid::Uuid;

use crate::support::{
    Failure, Lab, MODEL, Reply, TestResult, backend, chat, lab_with, question, queue_wait_ms,
    student, words,
};

const CHAT: &str = "/api/gateway/v1/chat/completions";
const READ_FILE_SCHEMA: &str = r#"{ "type": "object",  "required": ["path"], "properties": {"path": {"type": "string"}, "limit": {"type": "integer"}} }"#;
const READ_ARGUMENTS: &str = r#"{"path": "README.md"}"#;
const LIST_ARGUMENTS: &str = r#"{"directory": "crates", "depth": 2}"#;
const CONTEXT: u32 = 131_072;

async fn agents(backend: ScriptedInference) -> Result<(Lab, Arc<ScriptedInference>), Failure> {
    let backend = Arc::new(backend);
    let lab = lab_with(backend.clone()).await?;
    caps(&lab, 60_000, 512).await?;
    Ok((lab, backend))
}

async fn caps(lab: &Lab, prompt: u32, answer: u32) -> Result<Value, Failure> {
    lab.configure(|settings| {
        settings["playground_caps"] =
            json!({ "prompt_tokens": prompt, "completion_tokens": answer });
    })
    .await
}

fn read_call() -> ToolCall {
    ToolCall {
        id: "call-read-1".to_owned(),
        name: "read_file".to_owned(),
        arguments: READ_ARGUMENTS.to_owned(),
    }
}

fn list_call() -> ToolCall {
    ToolCall {
        id: "call-list-2".to_owned(),
        name: "list_files".to_owned(),
        arguments: LIST_ARGUMENTS.to_owned(),
    }
}

fn tools() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Reads a file from the project.",
                "parameters": { "type": "object", "properties": { "path": { "type": "string" } } }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "Lists a directory.",
                "parameters": { "type": "object", "properties": { "directory": { "type": "string" } } }
            }
        }
    ])
}

fn agent_question(text: &str, stream: bool) -> Value {
    json!({
        "model": MODEL,
        "messages": [
            { "role": "system", "content": "You are a coding agent." },
            { "role": "user", "content": text }
        ],
        "tools": tools(),
        "stream": stream
    })
}

fn raw(caller: &Caller, body: String) -> Result<Request<Body>, Failure> {
    Ok(Request::builder()
        .method(Method::POST)
        .uri(CHAT)
        .extension(caller.clone())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))?)
}

fn chunks(reply: &Reply) -> Result<Vec<Value>, Failure> {
    Ok(reply
        .events()
        .iter()
        .filter(|event| *event != "[DONE]")
        .map(|event| serde_json::from_str(event))
        .collect::<Result<_, _>>()?)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Assembled {
    id: String,
    kind: String,
    name: String,
    arguments: String,
    pieces: usize,
}

fn assembled(chunks: &[Value]) -> BTreeMap<u64, Assembled> {
    let mut calls: BTreeMap<u64, Assembled> = BTreeMap::new();
    for chunk in chunks {
        let Some(pieces) = chunk["choices"][0]["delta"]["tool_calls"].as_array() else {
            continue;
        };
        for piece in pieces {
            let call = calls
                .entry(piece["index"].as_u64().unwrap_or(u64::MAX))
                .or_default();
            let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            call.id.push_str(&text(&piece["id"]));
            call.kind.push_str(&text(&piece["type"]));
            call.name.push_str(&text(&piece["function"]["name"]));
            call.arguments
                .push_str(&text(&piece["function"]["arguments"]));
            call.pieces += 1;
        }
    }
    calls
}

fn said(role: Role, content: &str) -> ToolChatMessage {
    ToolChatMessage::Text(ChatMessage {
        role,
        content: content.to_owned(),
        images: Vec::new(),
    })
}

#[tokio::test]
async fn a_request_with_tools_reaches_the_model_with_its_tools_its_choice_and_its_history()
-> TestResult {
    let (lab, backend) = agents(backend()?).await?;
    let asker = student();
    let body = format!(
        r#"{{
            "model": "{MODEL}",
            "messages": [
                {{"role": "system", "content": "You are a coding agent."}},
                {{"role": "user", "content": "What does the README say?"}},
                {{"role": "assistant", "content": null, "tool_calls": [
                    {{"id": "call-7", "type": "function", "function": {{"name": "read_file", "arguments": "{{\"path\": \"README.md\"}}"}}}}
                ]}},
                {{"role": "tool", "tool_call_id": "call-7", "content": "REVA AI Studio"}}
            ],
            "tools": [
                {{"type": "function", "function": {{"name": "read_file", "description": "Reads a file from the project.", "parameters": {READ_FILE_SCHEMA}, "strict": true}}}},
                {{"type": "function", "function": {{"name": "mcp__files__list.all"}}}}
            ],
            "tool_choice": {{"type": "function", "function": {{"name": "read_file"}}}},
            "parallel_tool_calls": false,
            "max_tokens": 200
        }}"#
    );

    let reply = lab.send(raw(&asker, body)?).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(
        backend.tool_chats(),
        vec![ToolChatRequest {
            model: studio_ports::inference::ModelId::new(MODEL)?,
            messages: vec![
                said(Role::System, "You are a coding agent."),
                said(Role::User, "What does the README say?"),
                ToolChatMessage::Calls {
                    content: String::new(),
                    calls: vec![ToolCall {
                        id: "call-7".to_owned(),
                        name: "read_file".to_owned(),
                        arguments: READ_ARGUMENTS.to_owned(),
                    }],
                },
                ToolChatMessage::Result {
                    call_id: "call-7".to_owned(),
                    content: "REVA AI Studio".to_owned(),
                },
            ],
            max_tokens: NonZeroU32::new(200).ok_or("200 is positive")?,
            thinking: Thinking::ModelDefault,
            tools: vec![
                ToolDefinition {
                    name: "read_file".to_owned(),
                    description: Some("Reads a file from the project.".to_owned()),
                    parameters: Some(READ_FILE_SCHEMA.to_owned()),
                    strict: Some(true),
                },
                ToolDefinition {
                    name: "mcp__files__list.all".to_owned(),
                    description: None,
                    parameters: None,
                    strict: None,
                },
            ],
            tool_choice: Some(ToolChoice::Function("read_file".to_owned())),
            parallel_tool_calls: Some(false),
            sampling: Sampling::default(),
            user: Some(asker.user().as_uuid()),
        }]
    );
    assert_eq!(backend.chats(), Vec::new());
    Ok(())
}

#[tokio::test]
async fn a_tool_call_comes_back_in_one_body_with_the_tool_calls_finish_reason() -> TestResult {
    let (lab, _) = agents(backend()?.with_tool_calls([read_call()])).await?;

    let reply = lab
        .ask(&student(), &agent_question("Read the README.", false), None)
        .await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let completion = reply.json()?;
    assert_eq!(completion["object"], "chat.completion");
    assert_eq!(
        completion["choices"][0],
        json!({
            "index": 0,
            "message": {
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": "call-read-1",
                    "type": "function",
                    "function": { "name": "read_file", "arguments": READ_ARGUMENTS }
                }]
            },
            "finish_reason": "tool_calls"
        })
    );
    assert_eq!(completion["usage"]["completion_tokens"], 5);
    Ok(())
}

#[tokio::test]
async fn two_calls_in_one_answer_stream_as_deltas_that_join_back_into_both_calls() -> TestResult {
    let (lab, _) = agents(backend()?.with_tool_calls([read_call(), list_call()])).await?;
    let mut body = agent_question("Read the README and list the crates.", true);
    body["stream_options"] = json!({ "include_usage": true });

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(reply.events().last().map(String::as_str), Some("[DONE]"));
    let chunks = chunks(&reply)?;
    assert_eq!(chunks[0]["choices"][0]["delta"]["role"], "assistant");
    assert_eq!(
        chunks[0]["choices"][0]["delta"]["tool_calls"],
        json!([{
            "index": 0,
            "id": "call-read-1",
            "type": "function",
            "function": { "name": "read_file", "arguments": "" }
        }])
    );
    assert_eq!(
        chunks[1]["choices"][0]["delta"],
        json!({ "tool_calls": [{ "index": 0, "function": { "arguments": "{\"path" } }] })
    );
    let calls = assembled(&chunks);
    assert_eq!(
        calls.get(&0),
        Some(&Assembled {
            id: "call-read-1".to_owned(),
            kind: "function".to_owned(),
            name: "read_file".to_owned(),
            arguments: READ_ARGUMENTS.to_owned(),
            pieces: 5,
        })
    );
    assert_eq!(
        calls.get(&1),
        Some(&Assembled {
            id: "call-list-2".to_owned(),
            kind: "function".to_owned(),
            name: "list_files".to_owned(),
            arguments: LIST_ARGUMENTS.to_owned(),
            pieces: 7,
        })
    );
    assert_eq!(calls.len(), 2);
    let finish = &chunks[chunks.len() - 2];
    assert_eq!(finish["choices"][0]["finish_reason"], "tool_calls");
    assert_eq!(finish["choices"][0]["delta"], json!({}));
    assert_eq!(finish.get("usage"), None);
    let usage = &chunks[chunks.len() - 1];
    assert_eq!(usage["choices"], json!([]));
    assert_eq!(usage["usage"]["completion_tokens"], 12);
    assert_eq!(
        usage["usage"]["total_tokens"],
        usage["usage"]["prompt_tokens"].as_u64().unwrap_or(0) + 12
    );
    Ok(())
}

#[tokio::test]
async fn without_the_usage_option_the_last_chunk_still_carries_the_usage() -> TestResult {
    let (lab, _) = agents(backend()?.with_tool_calls([read_call()])).await?;

    let reply = lab
        .ask(&student(), &agent_question("Read the README.", true), None)
        .await?;

    let chunks = chunks(&reply)?;
    let last = &chunks[chunks.len() - 1];
    assert_eq!(last["choices"][0]["finish_reason"], "tool_calls");
    assert_eq!(last["usage"]["completion_tokens"], 5);
    Ok(())
}

#[tokio::test]
async fn a_coding_agent_loop_runs_from_the_question_through_a_tool_to_the_answer() -> TestResult {
    let (lab, backend) = agents(backend()?.with_tool_calls([read_call()]).with_reply([
        "The README",
        " describes",
        " REVA AI Studio.",
    ]))
    .await?;
    let ananya = lab.enrolled_student().await?;
    let secret = lab.key_secret(&ananya).await?;
    let mut conversation = agent_question("What does the README say?", true);

    let first = lab
        .with_key(&secret, Method::POST, CHAT, Some(&conversation))
        .await?;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    let first_chunks = chunks(&first)?;
    let calls = assembled(&first_chunks);
    let call = calls.get(&0).ok_or("the model called no tool")?;
    assert_eq!(
        first_chunks[first_chunks.len() - 1]["choices"][0]["finish_reason"],
        "tool_calls"
    );
    let history = conversation["messages"]
        .as_array_mut()
        .ok_or("the conversation has no messages")?;
    history.push(json!({
        "role": "assistant",
        "content": "",
        "tool_calls": [{
            "id": call.id,
            "type": "function",
            "function": { "name": call.name, "arguments": call.arguments }
        }]
    }));
    history.push(json!({
        "role": "tool",
        "tool_call_id": call.id,
        "content": "# REVA AI Studio\nA studio for AI labs."
    }));

    let second = lab
        .with_key(&secret, Method::POST, CHAT, Some(&conversation))
        .await?;

    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    let second_chunks = chunks(&second)?;
    let text: String = second_chunks
        .iter()
        .filter_map(|chunk| chunk["choices"][0]["delta"]["content"].as_str())
        .collect();
    assert_eq!(text, "The README describes REVA AI Studio.");
    assert!(assembled(&second_chunks).is_empty());
    assert_eq!(
        second_chunks[second_chunks.len() - 1]["choices"][0]["finish_reason"],
        "stop"
    );
    let sent = backend.tool_chats();
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[1].messages[2..],
        [
            ToolChatMessage::Calls {
                content: String::new(),
                calls: vec![read_call()],
            },
            ToolChatMessage::Result {
                call_id: "call-read-1".to_owned(),
                content: "# REVA AI Studio\nA studio for AI labs.".to_owned(),
            },
        ]
    );
    let rows = lab.sources(2).await?;
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert_eq!(row.source, "api_key");
        assert_eq!(row.user_id, ananya.user().as_uuid());
        assert!(row.access_key_id.is_some());
        assert_eq!(row.outcome, "completed");
    }
    Ok(())
}

#[tokio::test]
async fn text_parts_are_joined_and_an_audio_part_is_refused_in_plain_words() -> TestResult {
    let (lab, backend) = agents(backend()?).await?;
    let parts = json!({
        "model": MODEL,
        "messages": [
            { "role": "system", "content": [{ "type": "text", "text": "Answer briefly." }] },
            { "role": "user", "content": [
                { "type": "text", "text": "Here is the file." },
                { "type": "text", "text": "What does it do?" }
            ] }
        ]
    });
    let image = json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": [
            { "type": "text", "text": "What is in this picture?" },
            { "type": "input_audio", "input_audio": { "data": "AAAA", "format": "wav" } }
        ] }]
    });

    let joined = lab.ask(&student(), &parts, None).await?;
    let refused = lab.ask(&student(), &image, None).await?;

    assert_eq!(joined.status, StatusCode::OK, "{}", joined.text);
    let sent = backend.chats();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].messages[0].content, "Answer briefly.");
    assert_eq!(
        sent[0].messages[1].content,
        "Here is the file.\nWhat does it do?"
    );
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text);
    let error = &refused.json()?["error"];
    assert_eq!(error["code"], "invalid_request");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("messages[0] has a content part of type \"input_audio\""),
        "{message}"
    );
    assert!(message.contains("audio is not read"), "{message}");
    Ok(())
}

#[tokio::test]
async fn a_developer_message_is_given_to_the_model_as_a_system_message() -> TestResult {
    let (lab, backend) = agents(backend()?).await?;
    let body = json!({
        "model": MODEL,
        "messages": [
            { "role": "developer", "content": "Answer in one sentence." },
            { "role": "user", "content": "What is a tensor?" }
        ]
    });

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let sent = backend.chats();
    assert_eq!(sent[0].messages[0].role, Role::System);
    assert_eq!(sent[0].messages[0].content, "Answer in one sentence.");
    assert_eq!(sent[0].messages[1].role, Role::User);
    Ok(())
}

#[tokio::test]
async fn fields_the_gateway_does_not_know_are_left_aside_without_an_error() -> TestResult {
    let (lab, backend) = agents(backend()?.with_tool_calls([read_call()])).await?;
    let mut body = agent_question("Read the README.", true);
    for (field, value) in [
        ("temperature", json!(0.55)),
        ("top_p", json!(0.9)),
        ("seed", json!(7)),
        ("stop", json!(["</done>"])),
        ("frequency_penalty", json!(0)),
        ("reasoning_effort", json!("medium")),
        ("user", json!("opencode")),
        ("metadata", json!({ "session": "abc" })),
        ("response_format", json!({ "type": "text" })),
        (
            "stream_options",
            json!({ "include_usage": true, "include_obfuscation": false }),
        ),
        ("max_tokens", Value::Null),
        ("a_field_from_the_future", json!([1, 2, 3])),
    ] {
        body[field] = value;
    }
    body["messages"][1]["name"] = json!("ananya");
    body["tools"][0]["function"]["x-vendor"] = json!(true);

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(backend.tool_chats().len(), 1);
    assert_eq!(assembled(&chunks(&reply)?).len(), 1);
    Ok(())
}

#[tokio::test]
async fn tools_and_tool_messages_are_metered_as_prompt_and_tool_calls_as_completion() -> TestResult
{
    let (lab, _) = agents(backend()?.with_tool_calls([read_call()])).await?;
    let ananya = student();
    let plain = json!({
        "model": MODEL,
        "messages": [
            { "role": "system", "content": "You are a coding agent." },
            { "role": "user", "content": "Read the README." }
        ]
    });
    let mut with_history = agent_question("Read the README.", false);
    with_history["tool_choice"] = json!("none");
    let history = with_history["messages"]
        .as_array_mut()
        .ok_or("the conversation has no messages")?;
    history.push(json!({
        "role": "assistant",
        "tool_calls": [{
            "id": "call-read-1",
            "type": "function",
            "function": { "name": "read_file", "arguments": READ_ARGUMENTS }
        }]
    }));
    history.push(
        json!({ "role": "tool", "tool_call_id": "call-read-1", "content": "one two three four" }),
    );
    history.push(json!({ "role": "user", "content": "Go on." }));

    lab.ask(&ananya, &plain, None).await?;
    lab.ask(&ananya, &agent_question("Read the README.", false), None)
        .await?;
    lab.ask(&ananya, &with_history, None).await?;

    let rows = lab.sources(3).await?;
    let counted: Vec<(i32, i32)> = rows
        .iter()
        .map(|row| (row.prompt_tokens, row.completion_tokens))
        .collect();
    let tools = 8 + 5;
    assert_eq!(
        counted,
        [(8, 2), (8 + tools, 5), (8 + tools + 3 + 4 + 2, 2)]
    );
    Ok(())
}

#[tokio::test]
async fn a_tool_call_is_held_to_the_budget_like_any_answer() -> TestResult {
    let (lab, _) = agents(backend()?.with_tool_calls([read_call()])).await?;
    lab.enforce_budgets(true)?;
    let ananya = student();
    let user = ananya.user().as_uuid();
    lab.set_budget(&json!({
        "target": { "kind": "person", "id": user },
        "period": "day",
        "measure": "output",
        "limit_tokens": 4,
        "warn_percent": 50,
        "reason": "A small budget for the test"
    }))
    .await?;

    let first = lab
        .ask(&ananya, &agent_question("Read the README.", false), None)
        .await?;
    lab.settled(user, 1).await?;
    let second = lab
        .ask(&ananya, &agent_question("Read it again.", false), None)
        .await?;

    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    assert_eq!(first.header("x-studio-max-tokens"), Some("4"));
    let completion = first.json()?;
    assert_eq!(completion["usage"]["completion_tokens"], 4);
    assert_eq!(completion["choices"][0]["finish_reason"], "length");
    assert_eq!(
        second.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        second.text
    );
    assert_eq!(second.json()?["error"]["code"], "budget_exhausted");
    Ok(())
}

#[tokio::test]
async fn the_answer_cap_and_the_model_context_still_bound_a_request_with_tools() -> TestResult {
    let backend = Arc::new(
        backend()?.with_context_tokens(NonZeroU32::new(CONTEXT).ok_or("context is positive")?),
    );
    let lab = lab_with(backend.clone()).await?;
    caps(&lab, 70_000, 70_000).await?;
    let mut short = agent_question("Read the README.", false);
    short["max_tokens"] = json!(100_000);
    let mut long = agent_question(&"x".repeat(60_000 * 4), false);
    long["tools"] = json!([{
        "type": "function",
        "function": { "name": "pad", "description": "y".repeat(9_990 * 4) }
    }]);

    let capped = lab.ask(&student(), &short, None).await?;
    let fitted = lab.ask(&student(), &long, None).await?;

    assert_eq!(capped.status, StatusCode::OK, "{}", capped.text);
    assert_eq!(capped.header("x-studio-max-tokens"), Some("70000"));
    assert_eq!(fitted.status, StatusCode::OK, "{}", fitted.text);
    let sent = backend.tool_chats();
    assert_eq!(sent[0].max_tokens.get(), 70_000);
    let estimated = 6 + 60_000 + 1 + 9_990;
    let room = CONTEXT - estimated - estimated.div_ceil(4) - 2 * 8;
    assert_eq!(sent[1].max_tokens.get(), room);
    assert_eq!(
        fitted.header("x-studio-max-tokens"),
        Some(room.to_string().as_str())
    );
    Ok(())
}

#[tokio::test]
async fn tools_too_long_for_the_prompt_cap_are_refused_with_what_to_do() -> TestResult {
    let (lab, backend) = agents(backend()?).await?;
    caps(&lab, 20, 128).await?;

    let reply = lab
        .ask(&student(), &agent_question("Read the README.", false), None)
        .await?;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.text);
    let error = &reply.json()?["error"];
    assert_eq!(error["code"], "prompt_over_cap");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(message.contains("describe its tools"), "{message}");
    assert!(
        message.contains("more than the 20 prompt tokens allowed here"),
        "{message}"
    );
    assert_eq!(backend.tool_chats(), Vec::new());
    Ok(())
}

#[tokio::test]
async fn an_earlier_question_leaves_with_its_tool_calls_their_results_and_its_answer() -> TestResult
{
    let (lab, backend) = agents(backend()?).await?;
    caps(&lab, 40, 128).await?;
    let long = "z".repeat(120);
    let body = json!({
        "model": MODEL,
        "messages": [
            { "role": "system", "content": "Be brief." },
            { "role": "user", "content": long },
            { "role": "assistant", "content": "", "tool_calls": [
                { "id": "call-a", "type": "function", "function": { "name": "read_file", "arguments": "{}" } }
            ] },
            { "role": "tool", "tool_call_id": "call-a", "content": long },
            { "role": "assistant", "content": "Done." },
            { "role": "user", "content": "And now?" },
            { "role": "assistant", "content": "", "tool_calls": [
                { "id": "call-b", "type": "function", "function": { "name": "read_file", "arguments": "{}" } }
            ] },
            { "role": "tool", "tool_call_id": "call-b", "content": "short" }
        ],
        "tools": [{ "type": "function", "function": { "name": "read_file" } }]
    });

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let sent = backend.tool_chats();
    assert_eq!(
        sent[0].messages,
        vec![
            said(Role::System, "Be brief."),
            said(Role::User, "And now?"),
            ToolChatMessage::Calls {
                content: String::new(),
                calls: vec![ToolCall {
                    id: "call-b".to_owned(),
                    name: "read_file".to_owned(),
                    arguments: "{}".to_owned(),
                }],
            },
            ToolChatMessage::Result {
                call_id: "call-b".to_owned(),
                content: "short".to_owned(),
            },
        ]
    );
    Ok(())
}

fn call(id: &str, name: &str, arguments: &str) -> Value {
    json!({ "id": id, "type": "function", "function": { "name": name, "arguments": arguments } })
}

fn agent_exchange(number: usize, finished: bool) -> Vec<Value> {
    let read = format!("{{\"path\": \"src/file_{number:02}.rs\"}}");
    let mut exchange = vec![
        json!({ "role": "user", "content": format!("Task {number:02}: {}", "q".repeat(31)) }),
        json!({ "role": "assistant", "content": "", "tool_calls": [
            call(&format!("call-{number:02}-a"), "read_file", &read),
            call(&format!("call-{number:02}-b"), "read_file", &read)
        ] }),
        json!({ "role": "tool", "tool_call_id": format!("call-{number:02}-a"), "content": "a".repeat(400) }),
        json!({ "role": "tool", "tool_call_id": format!("call-{number:02}-b"), "content": "b".repeat(400) }),
    ];
    if finished {
        exchange.extend([
            json!({ "role": "assistant", "content": null, "tool_calls": [
                call(&format!("call-{number:02}-c"), "bash", "{\"command\": \"cargo test\"}")
            ] }),
            json!({ "role": "tool", "tool_call_id": format!("call-{number:02}-c"), "content": "c".repeat(200) }),
            json!({ "role": "assistant", "content": format!("Done {number:02}: {}", "d".repeat(71)) }),
        ]);
    }
    exchange
}

fn well_formed(messages: &[ToolChatMessage]) -> Result<(), Failure> {
    let mut awaited: Vec<String> = Vec::new();
    let mut before: Option<&ToolChatMessage> = None;
    let mut opened = false;
    for message in messages {
        match message {
            ToolChatMessage::Result { call_id, .. } => {
                let place = awaited
                    .iter()
                    .position(|id| id == call_id)
                    .ok_or_else(|| format!("the result of {call_id} has no call before it"))?;
                awaited.remove(place);
            }
            other => {
                if let Some(id) = awaited.first() {
                    return Err(format!("the call {id} has no result after it").into());
                }
                match other {
                    ToolChatMessage::Text(text) if text.role == Role::System => {}
                    ToolChatMessage::Text(text) if text.role == Role::User => {
                        if matches!(before, Some(ToolChatMessage::Text(last)) if last.role == Role::User)
                        {
                            return Err("two user messages follow each other".into());
                        }
                        opened = true;
                    }
                    _ if !opened => {
                        return Err("the history opens with an assistant message".into());
                    }
                    ToolChatMessage::Calls { calls, .. } => {
                        awaited = calls.iter().map(|call| call.id.clone()).collect();
                    }
                    _ => {}
                }
            }
        }
        if !matches!(message, ToolChatMessage::Text(text) if text.role == Role::System) {
            before = Some(message);
        }
    }
    match awaited.first() {
        Some(id) => Err(format!("the call {id} has no result after it").into()),
        None => Ok(()),
    }
}

#[tokio::test]
async fn a_long_coding_session_loses_whole_earlier_exchanges_and_nothing_is_left_dangling()
-> TestResult {
    let (lab, backend) = agents(backend()?).await?;
    caps(&lab, 1_000, 128).await?;
    let mut messages = vec![json!({ "role": "system", "content": "s".repeat(40) })];
    for number in 0..12 {
        messages.extend(agent_exchange(number, true));
    }
    messages.extend(agent_exchange(12, false));
    let sent_by_the_client = messages.len();
    let body = json!({
        "model": MODEL,
        "messages": messages,
        "tools": [tool_named("read_file"), tool_named("bash")]
    });

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(sent_by_the_client, 1 + 12 * 7 + 4);
    let sent = backend.tool_chats();
    let kept = &sent[0].messages;
    well_formed(kept)?;
    assert_eq!(kept.len(), 1 + 2 * 7 + 4, "{kept:?}");
    assert_eq!(kept[0], said(Role::System, &"s".repeat(40)));
    let questions: Vec<&str> = kept
        .iter()
        .filter_map(|message| match message {
            ToolChatMessage::Text(text) if text.role == Role::User => text.content.get(..7),
            _ => None,
        })
        .collect();
    assert_eq!(questions, ["Task 10", "Task 11", "Task 12"]);
    assert_eq!(
        kept.last(),
        Some(&ToolChatMessage::Result {
            call_id: "call-12-b".to_owned(),
            content: "b".repeat(400),
        })
    );
    Ok(())
}

#[tokio::test]
async fn the_checker_of_a_well_formed_history_catches_each_way_it_can_break() -> TestResult {
    let calls = ToolChatMessage::Calls {
        content: String::new(),
        calls: vec![read_call()],
    };
    let result = ToolChatMessage::Result {
        call_id: "call-read-1".to_owned(),
        content: "text".to_owned(),
    };
    let user = said(Role::User, "Hi");

    assert!(well_formed(&[user.clone(), calls.clone(), result.clone()]).is_ok());
    assert!(well_formed(&[user.clone(), result.clone()]).is_err());
    assert!(well_formed(&[user.clone(), calls.clone()]).is_err());
    assert!(well_formed(&[user.clone(), calls.clone(), user.clone()]).is_err());
    assert!(well_formed(&[calls, result]).is_err());
    assert!(well_formed(&[said(Role::Assistant, "Hello"), user.clone()]).is_err());
    assert!(well_formed(&[user.clone(), user]).is_err());
    Ok(())
}

#[tokio::test]
async fn a_tool_result_the_model_must_read_is_refused_when_too_long_and_not_cut_from_its_call()
-> TestResult {
    let (lab, backend) = agents(backend()?).await?;
    caps(&lab, 60, 128).await?;
    let body = json!({
        "model": MODEL,
        "messages": [
            { "role": "user", "content": "Read it." },
            { "role": "assistant", "content": "", "tool_calls": [
                { "id": "call-a", "type": "function", "function": { "name": "read_file", "arguments": "{}" } }
            ] },
            { "role": "tool", "tool_call_id": "call-a", "content": "z".repeat(400) }
        ],
        "tools": [{ "type": "function", "function": { "name": "read_file" } }]
    });

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.text);
    assert_eq!(reply.json()?["error"]["code"], "prompt_over_cap");
    assert_eq!(backend.tool_chats(), Vec::new());
    Ok(())
}

async fn refusal(lab: &Lab, body: &Value) -> Result<String, Failure> {
    let reply = lab.ask(&student(), body, None).await?;
    if reply.status != StatusCode::BAD_REQUEST {
        return Err(format!("expected 400, got {}: {}", reply.status, reply.text).into());
    }
    let error = reply.json()?["error"].clone();
    if error["code"] != "invalid_request" || error["type"] != "invalid_request_error" {
        return Err(format!("unexpected error shape: {error}").into());
    }
    Ok(error["message"].as_str().unwrap_or_default().to_owned())
}

fn tool_named(name: &str) -> Value {
    json!({ "type": "function", "function": { "name": name } })
}

#[tokio::test]
async fn requests_past_the_bounds_are_refused_with_the_bound_named() -> TestResult {
    let (lab, backend) = agents(backend()?).await?;
    let mut too_many_tools = agent_question("Hi", false);
    too_many_tools["tools"] = (0..257)
        .map(|index| tool_named(&format!("tool_{index}")))
        .collect();
    let mut too_much_schema = agent_question("Hi", false);
    too_much_schema["tools"] = json!([{
        "type": "function",
        "function": { "name": "big", "description": "d".repeat(1024 * 1024 + 1) }
    }]);
    let too_many_messages = json!({
        "model": MODEL,
        "messages": (0..4097).map(|_| json!({ "role": "user", "content": "Hi" })).collect::<Vec<_>>()
    });

    let tools = refusal(&lab, &too_many_tools).await?;
    let schema = refusal(&lab, &too_much_schema).await?;
    let messages = refusal(&lab, &too_many_messages).await?;

    assert!(
        tools.contains("offers 257 tools; the gateway accepts at most 256"),
        "{tools}"
    );
    assert!(schema.contains("accepts at most 1048576"), "{schema}");
    assert!(
        messages.contains("has 4097 messages; the gateway accepts at most 4096"),
        "{messages}"
    );
    assert_eq!(backend.tool_chats(), Vec::new());
    assert_eq!(backend.chats(), Vec::new());
    Ok(())
}

#[tokio::test]
async fn an_administrator_can_move_the_bounds() -> TestResult {
    let (lab, backend) = agents(backend()?).await?;
    let offering = |count: usize| {
        let mut body = agent_question("Hi", false);
        body["tools"] = (0..count)
            .map(|index| tool_named(&format!("tool_{index}")))
            .collect();
        body
    };
    let long = json!({
        "model": MODEL,
        "messages": (0..101).map(|_| json!({ "role": "user", "content": "Hi" })).collect::<Vec<_>>()
    });
    let mut wordy = agent_question("Hi", false);
    wordy["tools"][0]["function"]["description"] = json!("d".repeat(64 * 1024));

    lab.state.features.set(&MAX_TOOLS, &json!(2))?;
    lab.state.features.set(&MAX_MESSAGES, &json!(100))?;
    lab.state.features.set(&MAX_TOOL_SCHEMA_KIB, &json!(64))?;
    let tools = refusal(&lab, &offering(3)).await?;
    let messages = refusal(&lab, &long).await?;
    let schema = refusal(&lab, &wordy).await?;
    lab.state.features.set(&MAX_TOOLS, &json!(300))?;
    let accepted = lab.ask(&student(), &offering(300), None).await?;

    assert!(tools.contains("accepts at most 2"), "{tools}");
    assert!(tools.contains("Most tools in one API request"), "{tools}");
    assert!(messages.contains("accepts at most 100"), "{messages}");
    assert!(schema.contains("accepts at most 65536"), "{schema}");
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.text);
    assert_eq!(backend.tool_chats().len(), 1);
    assert_eq!(backend.tool_chats()[0].tools.len(), 300);
    Ok(())
}

#[tokio::test]
async fn the_bounds_are_settings_an_administrator_sees_with_generous_defaults() -> TestResult {
    let defaults: Vec<(&str, i64)> = Gateway::new(
        Arc::new(backend()?),
        Arc::new(crate::support::labs_open_to_everyone()),
    )
    .policies()
    .iter()
    .filter_map(|field| match field.kind {
        PolicyKind::Number { default, .. } => Some((field.key, default)),
        _ => None,
    })
    .filter(|(key, _)| key.starts_with("gateway.max_"))
    .collect();

    assert_eq!(
        defaults,
        [
            ("gateway.max_tools", 256),
            ("gateway.max_tool_schema_kib", 1024),
            ("gateway.max_messages", 4096),
            ("gateway.max_images", 4),
            ("gateway.max_image_mib", 10),
            ("gateway.max_file_mib", 10),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn malformed_tools_choices_and_tool_messages_are_refused_in_plain_words() -> TestResult {
    let (lab, backend) = agents(backend()?).await?;
    let with = |change: &dyn Fn(&mut Value)| {
        let mut body = agent_question("Hi", false);
        change(&mut body);
        body
    };
    let cases = [
        (
            with(&|body| body["tools"][0]["type"] = json!("web_search")),
            "tools[0] has type \"web_search\"; the gateway accepts function tools only",
        ),
        (
            with(&|body| body["tools"][1]["function"]["name"] = json!("list files!")),
            "tools[1] is named \"list files!\"",
        ),
        (
            with(&|body| body["tools"][0]["function"]["name"] = json!("n".repeat(129))),
            "a function name is 1 to 128 letters, digits, underscores, hyphens and dots",
        ),
        (
            with(&|body| body["tools"][0]["function"]["parameters"] = json!("a string")),
            "The parameters of tool \"read_file\" must be a JSON schema object",
        ),
        (
            with(&|body| body["tool_choice"] = json!("sometimes")),
            "tool_choice must be \"none\", \"auto\", \"required\"",
        ),
        (
            with(&|body| {
                body["tool_choice"] = json!({ "type": "function", "function": { "name": "bash" } });
            }),
            "tool_choice names the function \"bash\", which is not among the tools",
        ),
        (
            with(&|body| {
                body["tools"] = json!([]);
                body["tool_choice"] = json!("required");
            }),
            "tool_choice is \"required\" but the request offers no tools",
        ),
        (
            with(&|body| body["messages"][1] = json!({ "role": "tool", "content": "orphan" })),
            "messages[1] is a tool result without a tool_call_id",
        ),
        (
            with(&|body| {
                body["messages"][1] = json!({
                    "role": "assistant",
                    "tool_calls": [{ "type": "function", "function": { "name": "read_file" } }]
                });
            }),
            "messages[1] has a tool call without an id",
        ),
        (
            with(&|body| body["messages"][1] = json!({ "role": "user" })),
            "messages[1] has no content",
        ),
    ];

    for (body, expected) in cases {
        let message = refusal(&lab, &body).await?;
        assert!(message.contains(expected), "{expected}: {message}");
    }
    assert_eq!(backend.tool_chats(), Vec::new());
    Ok(())
}

fn mcp_tools(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| {
            json!({
                "type": "function",
                "function": {
                    "name": format!("mcp__server{}__tool_{index}", index % 6),
                    "description": format!("Tool {index} of an MCP server: {}", "does one thing. ".repeat(12)),
                    "parameters": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "What to look for." },
                            "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
                        },
                        "required": ["query"]
                    }
                }
            })
        })
        .collect()
}

#[tokio::test]
async fn a_session_with_120_mcp_tools_a_skill_and_a_200_kb_tool_result_goes_through() -> TestResult
{
    let backend = Arc::new(
        backend()?
            .with_context_tokens(NonZeroU32::new(CONTEXT).ok_or("context is positive")?)
            .with_reply(["The log", " shows", " one failure."]),
    );
    let lab = lab_with(backend.clone()).await?;
    caps(&lab, 100_000, 4_096).await?;
    let skill = format!(
        "You are a coding agent.\n<skill name=\"release-notes\">\n{}\n</skill>",
        "Write release notes from the merged pull requests. ".repeat(200)
    );
    let log = "2026-12-17T09:00:00Z INFO build step finished without warnings\n".repeat(3_300);
    assert!(log.len() > 200 * 1024);
    let body = json!({
        "model": MODEL,
        "stream": true,
        "stream_options": { "include_usage": true },
        "messages": [
            { "role": "system", "content": skill },
            { "role": "user", "content": "Why did the build fail?" },
            { "role": "assistant", "content": null, "tool_calls": [{
                "id": "call_0123456789abcdef",
                "type": "function",
                "function": { "name": "mcp__server3__tool_3", "arguments": "{\"query\": \"build log\"}" }
            }] },
            { "role": "tool", "tool_call_id": "call_0123456789abcdef", "content": log }
        ],
        "tools": mcp_tools(120)
    });

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let sent = backend.tool_chats();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].tools.len(), 120);
    assert_eq!(sent[0].tools[119].name, "mcp__server5__tool_119");
    assert_eq!(sent[0].messages.len(), 4);
    assert_eq!(sent[0].messages[0].content(), skill);
    assert_eq!(sent[0].messages[3].content(), log);
    let chunks = chunks(&reply)?;
    let text: String = chunks
        .iter()
        .filter_map(|chunk| chunk["choices"][0]["delta"]["content"].as_str())
        .collect();
    assert_eq!(text, "The log shows one failure.");
    let rows = lab.sources(1).await?;
    assert!(rows[0].prompt_tokens > 25_000, "{rows:?}");
    Ok(())
}

#[tokio::test]
async fn a_model_server_without_tool_calling_is_named_with_the_flags_it_needs() -> TestResult {
    let (lab, backend) = agents(backend()?.without_tool_calling()).await?;
    let ananya = student();

    let refused = lab
        .ask(&ananya, &agent_question("Read the README.", true), None)
        .await?;
    let plain = lab.ask(&ananya, &question("Hello"), None).await?;

    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text);
    let error = &refused.json()?["error"];
    assert_eq!(error["code"], "tool_calling_not_enabled");
    assert_eq!(error["type"], "invalid_request_error");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(
        message.starts_with(&format!(
            "Tool calling is not enabled on the model server for {MODEL}."
        )),
        "{message}"
    );
    assert!(message.contains("--enable-auto-tool-choice"), "{message}");
    assert!(message.contains("--tool-call-parser"), "{message}");
    assert_eq!(plain.status, StatusCode::OK, "{}", plain.text);
    assert_eq!(backend.tool_chats().len(), 1);
    let rows = lab.sources(2).await?;
    assert_eq!(rows[0].outcome, "failed");
    assert_eq!(rows[0].completion_tokens, 0);
    assert_eq!(rows[1].outcome, "completed");
    Ok(())
}

#[tokio::test]
async fn a_request_with_tools_is_refused_without_a_sign_in_a_key_or_the_permission() -> TestResult {
    let (lab, backend) = agents(backend()?.with_tool_calls([read_call()])).await?;
    let body = agent_question("Read the README.", false);
    let unsigned = Request::builder()
        .method(Method::POST)
        .uri(CHAT)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&body)?))?;
    let ananya = lab.enrolled_student().await?;
    let secret = lab.key_secret(&ananya).await?;
    sqlx::query("DELETE FROM role_assignments WHERE user_id = $1")
        .bind(ananya.user().as_uuid())
        .execute(lab.pool())
        .await?;
    let without_the_right = Caller::new(UserId::from_uuid(Uuid::now_v7()), [VIEW_OWN_USAGE]);

    let nobody = lab.send(unsigned).await?;
    let wrong_key = lab
        .with_key("studio-key-not-a-real-key", Method::POST, CHAT, Some(&body))
        .await?;
    let lost_access = lab
        .with_key(&secret, Method::POST, CHAT, Some(&body))
        .await?;
    let no_permission = lab.send(chat(&without_the_right, &body, None)?).await?;

    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong_key.status, StatusCode::UNAUTHORIZED);
    assert_eq!(lost_access.status, StatusCode::FORBIDDEN);
    assert_eq!(no_permission.status, StatusCode::FORBIDDEN);
    assert_eq!(backend.tool_chats(), Vec::new());
    assert!(lab.sources(0).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_request_with_tools_waits_its_turn_like_any_other() -> TestResult {
    let (lab, _) = agents(
        backend()?
            .with_reply(words(40))
            .with_token_interval(Duration::from_millis(25)),
    )
    .await?;
    lab.configure(|settings| {
        settings["max_in_flight"] = json!(1);
        settings["queue_budget_seconds"] = json!(30);
        settings["slots"] =
            json!({ "live_class": 1, "graded_work": 1, "tutor": 1, "playground": 1 });
    })
    .await?;
    let ananya = student();

    let running = lab
        .open(chat(&ananya, &agent_question("Read it all.", true), None)?)
        .await?;
    let again = agent_question("And this too.", false);
    let (same_person, someone_else, ()) = tokio::try_join!(
        lab.ask(&ananya, &again, None),
        async {
            lab.queue_shows(&["classes", "playground", "waiting"], 1)
                .await?;
            lab.ask(&student(), &agent_question("Me too.", false), None)
                .await
        },
        async {
            lab.queue_shows(&["classes", "playground", "waiting"], 2)
                .await?;
            drop(running);
            Ok::<_, Failure>(())
        }
    )?;
    let afterwards = lab
        .ask(&ananya, &agent_question("Now this.", false), None)
        .await?;

    assert_eq!(same_person.status, StatusCode::OK, "{}", same_person.text);
    assert!(queue_wait_ms(&same_person.headers).is_some_and(|wait| wait > 0));
    assert_eq!(someone_else.status, StatusCode::OK, "{}", someone_else.text);
    assert!(queue_wait_ms(&someone_else.headers).is_some_and(|wait| wait > 0));
    assert_eq!(afterwards.status, StatusCode::OK, "{}", afterwards.text);
    Ok(())
}

fn tool_request(stream: bool) -> Value {
    let mut body = agent_question("Read the README.", stream);
    body["tools"] = Value::Null;
    if let Some(messages) = body["messages"].as_array_mut() {
        messages.push(
            json!({ "role": "assistant", "content": null, "tool_calls": [
            call("call-old", "read_file", READ_ARGUMENTS)
        ] }),
        );
        messages.push(json!({ "role": "tool", "tool_call_id": "call-old", "content": "# Old" }));
    }
    body
}

#[tokio::test]
async fn a_lab_token_cannot_drive_a_coding_agent_but_still_chats_and_a_key_still_calls_tools()
-> TestResult {
    let (lab, backend) = agents(backend()?.with_tool_calls([read_call()])).await?;
    let ananya = lab.enrolled_student().await?;
    let token = lab.mint(&ananya, "g09-class").await?;
    let key = lab.key_secret(&ananya).await?;

    let offered = lab
        .ask(
            &ananya,
            &agent_question("Read the README.", false),
            Some(&token),
        )
        .await?;
    let offered_streaming = lab
        .ask(
            &ananya,
            &agent_question("Read the README.", true),
            Some(&token),
        )
        .await?;
    let tool_history = lab.ask(&ananya, &tool_request(false), Some(&token)).await?;
    let plain = lab.ask(&ananya, &question("Hi"), Some(&token)).await?;
    let with_key = lab
        .with_key(
            &key,
            Method::POST,
            CHAT,
            Some(&agent_question("Read the README.", false)),
        )
        .await?;

    for refused in [&offered, &offered_streaming, &tool_history] {
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
        let error = &refused.json()?["error"];
        assert_eq!(error["code"], "tools_not_allowed_in_lab");
        let message = error["message"].as_str().unwrap_or_default();
        assert!(message.contains("personal access key"), "{message}");
        assert!(message.contains("not available on lab tokens"), "{message}");
    }
    assert_eq!(plain.status, StatusCode::OK, "{}", plain.text);
    assert_eq!(with_key.status, StatusCode::OK, "{}", with_key.text);
    assert_eq!(
        with_key.json()?["choices"][0]["finish_reason"],
        "tool_calls"
    );
    assert_eq!(backend.tool_chats().len(), 1);
    assert_eq!(backend.chats().len(), 1);
    let rows = lab.usage_rows(2).await?;
    assert_eq!(rows.len(), 2);
    Ok(())
}

#[tokio::test]
async fn a_client_that_leaves_mid_tool_call_is_charged_for_the_arguments_it_received() -> TestResult
{
    let long_arguments = format!("{{\"text\": \"{}\"}}", "x".repeat(1200));
    let (lab, _) = agents(
        backend()?
            .with_tool_calls([
                ToolCall {
                    id: "call-long".to_owned(),
                    name: "read_file".to_owned(),
                    arguments: long_arguments.clone(),
                },
                ToolCall {
                    id: "call-after".to_owned(),
                    name: "list_files".to_owned(),
                    arguments: LIST_ARGUMENTS.to_owned(),
                },
            ])
            .with_token_interval(Duration::from_millis(2)),
    )
    .await?;
    let ananya = student();

    let response = lab
        .open(chat(&ananya, &agent_question("Write it.", true), None)?)
        .await?;
    let mut body = response.into_body().into_data_stream();
    let mut received = String::new();
    while !received.contains("call-after") {
        let piece = futures::StreamExt::next(&mut body)
            .await
            .ok_or("the answer ended before the second call began")??;
        received.push_str(&String::from_utf8_lossy(&piece));
    }
    drop(body);

    assert!(!received.contains("\"usage\""), "{received}");
    let rows = lab.usage_rows(1).await?;
    assert_eq!(rows[0].outcome, "cancelled");
    let estimate = i32::try_from(long_arguments.chars().count().div_ceil(4))?;
    let pieces = i32::try_from(long_arguments.chars().count().div_ceil(6) + 2)?;
    assert!(estimate > pieces);
    assert!(
        rows[0].completion_tokens >= estimate,
        "{} < {estimate}",
        rows[0].completion_tokens
    );
    Ok(())
}

#[tokio::test]
async fn a_body_above_the_usual_two_mib_is_read_and_one_above_sixteen_mib_is_refused_plainly()
-> TestResult {
    let (lab, _) = agents(backend()?).await?;
    let mut roomy = agent_question("Hi", false);
    roomy["metadata"] = json!({ "note": "n".repeat(3 * 1024 * 1024) });
    let mut oversized = agent_question("Hi", false);
    oversized["metadata"] = json!({ "note": "n".repeat(17 * 1024 * 1024) });

    let read = lab.send(raw(&student(), roomy.to_string())?).await?;
    let refused = lab.send(raw(&student(), oversized.to_string())?).await?;

    assert_eq!(read.status, StatusCode::OK, "{}", read.text);
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text);
    let message = refused.json()?["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(
        message.contains("larger than the 16 MiB the gateway reads"),
        "{message}"
    );
    Ok(())
}
