use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};

use crate::support::{Failure, Lab, MODEL, TestResult, lab_with, student};
use crate::vllm::{MockRouter, Next, started};

const CHAT: &str = "/api/gateway/v1/chat/completions";
const RECORDED_TOOL_CALL: &str =
    include_str!("../../../../studio-cluster/tests/vllm/fixtures/tool_call_stream.sse");
const RECORDED_PARALLEL_CALLS: &str =
    include_str!("../../../../studio-cluster/tests/vllm/fixtures/parallel_tool_calls_stream.sse");
const BASH_SCHEMA: &str = r#"{ "type": "object",  "required": ["command"], "properties": {"command": {"type": "string"}, "timeout": {"type": "integer"}} }"#;
const FINISHED_WITHOUT_A_CALL: &str = concat!(
    "data: {\"id\":\"chatcmpl-9a1\",\"object\":\"chat.completion.chunk\",\"created\":1764662400,\"model\":\"student-chat\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\n",
    "data: {\"id\":\"chatcmpl-9a1\",\"object\":\"chat.completion.chunk\",\"created\":1764662400,\"model\":\"student-chat\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Nothing to run.\"},\"finish_reason\":null}]}\n\n",
    "data: {\"id\":\"chatcmpl-9a1\",\"object\":\"chat.completion.chunk\",\"created\":1764662400,\"model\":\"student-chat\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\"},\"finish_reason\":\"tool_calls\"}]}\n\n",
    "data: {\"id\":\"chatcmpl-9a1\",\"object\":\"chat.completion.chunk\",\"created\":1764662400,\"model\":\"student-chat\",\"choices\":[],\"usage\":{\"prompt_tokens\":40,\"total_tokens\":44,\"completion_tokens\":4}}\n\n",
    "data: [DONE]\n\n",
);
const A_CALL_WITHOUT_A_NAME: &str = concat!(
    "data: {\"id\":\"chatcmpl-9a2\",\"object\":\"chat.completion.chunk\",\"created\":1764662400,\"model\":\"student-chat\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\n",
    "data: {\"id\":\"chatcmpl-9a2\",\"object\":\"chat.completion.chunk\",\"created\":1764662400,\"model\":\"student-chat\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"id\":\"call-unnamed\",\"type\":\"function\",\"index\":0,\"function\":{\"arguments\":\"{\\\"command\\\": \\\"rm -rf build\\\"}\"}}]},\"finish_reason\":null}]}\n\n",
    "data: {\"id\":\"chatcmpl-9a2\",\"object\":\"chat.completion.chunk\",\"created\":1764662400,\"model\":\"student-chat\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\"},\"finish_reason\":\"tool_calls\"}]}\n\n",
    "data: {\"id\":\"chatcmpl-9a2\",\"object\":\"chat.completion.chunk\",\"created\":1764662400,\"model\":\"student-chat\",\"choices\":[],\"usage\":{\"prompt_tokens\":40,\"total_tokens\":52,\"completion_tokens\":12}}\n\n",
    "data: [DONE]\n\n",
);
const TOOLS_OFF: &str =
    "\"auto\" tool choice requires --enable-auto-tool-choice and --tool-call-parser to be set";

async fn cluster() -> Result<(Lab, MockRouter), Failure> {
    let (mock, router) = started(|_| {}).await?;
    let lab = lab_with(Arc::new(router)).await?;
    lab.configure(|settings| {
        settings["playground_caps"] = json!({ "prompt_tokens": 60_000, "completion_tokens": 512 });
    })
    .await?;
    Ok((lab, mock))
}

fn bash_tool() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "bash",
            "description": "Runs a shell command in the project.",
            "parameters": { "type": "object", "properties": { "command": { "type": "string" } } }
        }
    })
}

fn asking(text: &str, stream: bool) -> Value {
    json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": text }],
        "tools": [bash_tool()],
        "stream": stream
    })
}

fn chunks(events: &[String]) -> Result<Vec<Value>, Failure> {
    Ok(events
        .iter()
        .filter(|event| *event != "[DONE]")
        .map(|event| serde_json::from_str(event))
        .collect::<Result<_, _>>()?)
}

#[tokio::test]
async fn the_model_server_receives_the_tools_as_the_client_wrote_them_and_the_whole_history()
-> TestResult {
    let (lab, mock) = cluster().await?;
    let body = format!(
        r#"{{
            "model": "{MODEL}",
            "temperature": 0.2,
            "messages": [
                {{"role": "developer", "content": "You are a coding agent."}},
                {{"role": "user", "content": [{{"type": "text", "text": "Clone the repository."}}]}},
                {{"role": "assistant", "content": null, "tool_calls": [
                    {{"id": "call-7", "type": "function", "function": {{"name": "bash", "arguments": "{{\"command\": \"git clone https://example.org/repo.git\"}}"}}}}
                ]}},
                {{"role": "tool", "tool_call_id": "call-7", "content": "Cloning into 'repo'..."}}
            ],
            "tools": [
                {{"type": "function", "function": {{"name": "bash", "description": "Runs a shell command in the project.", "parameters": {BASH_SCHEMA}}}}},
                {{"type": "function", "function": {{"name": "mcp__github__create_issue"}}}}
            ],
            "tool_choice": "auto",
            "parallel_tool_calls": true
        }}"#
    );
    let request = Request::builder()
        .method(Method::POST)
        .uri(CHAT)
        .extension(student())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))?;

    let reply = lab.send(request).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let bodies = mock.chat_bodies();
    let raw = bodies.last().ok_or("no chat request reached the router")?;
    assert!(raw.contains(BASH_SCHEMA), "{raw}");
    let sent: Value = serde_json::from_str(raw)?;
    assert_eq!(
        sent["messages"],
        json!([
            { "role": "system", "content": "You are a coding agent." },
            { "role": "user", "content": "Clone the repository." },
            {
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": "call-7",
                    "type": "function",
                    "function": {
                        "name": "bash",
                        "arguments": "{\"command\": \"git clone https://example.org/repo.git\"}"
                    }
                }]
            },
            { "role": "tool", "content": "Cloning into 'repo'...", "tool_call_id": "call-7" }
        ])
    );
    assert_eq!(
        sent["tools"],
        json!([
            {
                "type": "function",
                "function": {
                    "name": "bash",
                    "description": "Runs a shell command in the project.",
                    "parameters": serde_json::from_str::<Value>(BASH_SCHEMA)?
                }
            },
            { "type": "function", "function": { "name": "mcp__github__create_issue" } }
        ])
    );
    assert_eq!(sent["tool_choice"], "auto");
    assert_eq!(sent["parallel_tool_calls"], true);
    assert_eq!(sent["max_tokens"], 512);
    assert_eq!(sent["temperature"], 0.2);
    Ok(())
}

#[tokio::test]
async fn a_request_without_tools_reaches_the_model_server_without_any_tool_field() -> TestResult {
    let (lab, mock) = cluster().await?;
    let body = json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": "What is a tensor?" }],
        "tool_choice": "auto",
        "parallel_tool_calls": true
    });

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let bodies = mock.chat_bodies();
    let sent: Value = serde_json::from_str(bodies.last().ok_or("nothing was sent")?)?;
    for absent in ["tools", "tool_choice", "parallel_tool_calls"] {
        assert_eq!(sent.get(absent), None, "{sent}");
    }
    Ok(())
}

#[tokio::test]
async fn a_tool_call_streamed_by_the_model_server_reaches_the_client_whole_with_the_thinking_apart()
-> TestResult {
    let (lab, mock) = cluster().await?;
    mock.next_answer(Next::Replay(RECORDED_TOOL_CALL));
    let mut body = asking("Clone the repository.", true);
    body["stream_options"] = json!({ "include_usage": true });

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let events = reply.events();
    assert_eq!(events.last().map(String::as_str), Some("[DONE]"));
    let chunks = chunks(&events)?;
    let thought: String = chunks
        .iter()
        .filter_map(|chunk| chunk["choices"][0]["delta"]["reasoning_content"].as_str())
        .collect();
    assert!(
        thought.starts_with("The user wants the repository cloned"),
        "{thought}"
    );
    let pieces: Vec<&Value> = chunks
        .iter()
        .filter_map(|chunk| chunk["choices"][0]["delta"]["tool_calls"].get(0))
        .collect();
    assert_eq!(
        pieces[0],
        &json!({
            "index": 0,
            "id": "chatcmpl-tool-4f1c9d",
            "type": "function",
            "function": { "name": "bash", "arguments": "" }
        })
    );
    assert!(pieces.len() > 2, "{pieces:?}");
    for piece in &pieces[1..] {
        assert_eq!(piece["index"], 0);
        assert_eq!(piece.get("id"), None);
        assert_eq!(piece["function"].get("name"), None);
    }
    let arguments: String = pieces
        .iter()
        .filter_map(|piece| piece["function"]["arguments"].as_str())
        .collect();
    assert_eq!(
        serde_json::from_str::<Value>(&arguments)?,
        json!({ "command": "git clone https://example.org/caf\u{e9}.git", "timeout": 120 })
    );
    assert!(
        chunks
            .iter()
            .all(|chunk| chunk["choices"][0]["delta"].get("content").is_none()),
        "{}",
        reply.text
    );
    assert_eq!(
        chunks[chunks.len() - 2]["choices"][0]["finish_reason"],
        "tool_calls"
    );
    assert_eq!(
        chunks[chunks.len() - 1]["usage"],
        json!({ "prompt_tokens": 412, "completion_tokens": 35, "total_tokens": 447 })
    );
    let rows = lab.sources(1).await?;
    assert_eq!(
        (rows[0].prompt_tokens, rows[0].completion_tokens),
        (412, 35)
    );
    assert_eq!(rows[0].outcome, "completed");
    Ok(())
}

#[tokio::test]
async fn two_calls_in_one_answer_of_the_model_server_come_back_in_one_body() -> TestResult {
    let (lab, mock) = cluster().await?;
    mock.next_answer(Next::Replay(RECORDED_PARALLEL_CALLS));

    let reply = lab
        .ask(&student(), &asking("Read both files.", false), None)
        .await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let completion = reply.json()?;
    assert_eq!(
        completion["choices"][0],
        json!({
            "index": 0,
            "message": {
                "role": "assistant",
                "content": "I'll read both files.",
                "tool_calls": [
                    {
                        "id": "chatcmpl-tool-a1",
                        "type": "function",
                        "function": { "name": "read_file", "arguments": "{\"path\": \"README.md\"}" }
                    },
                    {
                        "id": "chatcmpl-tool-b2",
                        "type": "function",
                        "function": { "name": "read_file", "arguments": "{\"path\": \"Cargo.toml\"}" }
                    }
                ]
            },
            "finish_reason": "tool_calls"
        })
    );
    assert_eq!(
        completion["usage"],
        json!({ "prompt_tokens": 96, "completion_tokens": 44, "total_tokens": 140 })
    );
    Ok(())
}

#[tokio::test]
async fn a_model_server_started_without_the_tool_flags_is_explained_to_the_developer() -> TestResult
{
    let (lab, mock) = cluster().await?;
    let ananya = student();
    mock.next_answer(Next::Refuse(StatusCode::BAD_REQUEST, TOOLS_OFF));

    let refused = lab
        .ask(&ananya, &asking("Clone the repository.", true), None)
        .await?;
    mock.next_answer(Next::Refuse(
        StatusCode::BAD_REQUEST,
        "This model's maximum context length is 8192 tokens.",
    ));
    let other = lab
        .ask(&ananya, &asking("Clone the repository.", true), None)
        .await?;

    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text);
    let error = &refused.json()?["error"];
    assert_eq!(error["code"], "tool_calling_not_enabled");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("Tool calling is not enabled on the model server"),
        "{message}"
    );
    assert!(message.contains("--enable-auto-tool-choice"), "{message}");
    assert!(message.contains("--tool-call-parser"), "{message}");
    assert_ne!(other.status, StatusCode::OK, "{}", other.text);
    assert_ne!(
        other.json()?["error"]["code"],
        "tool_calling_not_enabled",
        "{}",
        other.text
    );
    Ok(())
}

#[tokio::test]
async fn a_tool_calls_finish_without_any_call_reaches_the_client_as_an_ordinary_stop() -> TestResult
{
    let (lab, mock) = cluster().await?;
    mock.next_answer(Next::Replay(FINISHED_WITHOUT_A_CALL));
    let streamed = lab
        .ask(&student(), &asking("Anything to run?", true), None)
        .await?;
    mock.next_answer(Next::Replay(FINISHED_WITHOUT_A_CALL));
    let whole = lab
        .ask(&student(), &asking("Anything to run?", false), None)
        .await?;

    assert_eq!(streamed.status, StatusCode::OK, "{}", streamed.text);
    let chunks = chunks(&streamed.events())?;
    assert!(
        chunks
            .iter()
            .all(|chunk| chunk["choices"][0]["delta"].get("tool_calls").is_none()),
        "{}",
        streamed.text
    );
    assert_eq!(
        chunks[chunks.len() - 1]["choices"][0]["finish_reason"],
        "stop"
    );
    assert_eq!(whole.status, StatusCode::OK, "{}", whole.text);
    let choice = &whole.json()?["choices"][0];
    assert_eq!(choice["finish_reason"], "stop");
    assert_eq!(choice["message"]["content"], "Nothing to run.");
    assert_eq!(choice["message"].get("tool_calls"), None);
    Ok(())
}

#[tokio::test]
async fn a_tool_call_whose_name_never_arrives_ends_with_a_clear_error_not_a_silent_answer()
-> TestResult {
    let (lab, mock) = cluster().await?;
    mock.next_answer(Next::Replay(A_CALL_WITHOUT_A_NAME));
    let streamed = lab
        .ask(&student(), &asking("Clean the build.", true), None)
        .await?;
    mock.next_answer(Next::Replay(A_CALL_WITHOUT_A_NAME));
    let whole = lab
        .ask(&student(), &asking("Clean the build.", false), None)
        .await?;

    assert_eq!(streamed.status, StatusCode::OK, "{}", streamed.text);
    let events = streamed.events();
    assert_ne!(events.last().map(String::as_str), Some("[DONE]"));
    let chunks = chunks(&events)?;
    let last = &chunks[chunks.len() - 1];
    assert_eq!(last["error"]["code"], "answer_interrupted", "{last}");
    assert!(
        last["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("without naming the function")),
        "{last}"
    );
    assert!(
        chunks
            .iter()
            .all(|chunk| chunk["choices"][0]["finish_reason"].is_null()),
        "{}",
        streamed.text
    );
    assert_eq!(whole.status, StatusCode::BAD_GATEWAY, "{}", whole.text);
    let error = &whole.json()?["error"];
    assert_eq!(error["code"], "answer_interrupted");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains("without naming the function")),
        "{error}"
    );
    Ok(())
}
