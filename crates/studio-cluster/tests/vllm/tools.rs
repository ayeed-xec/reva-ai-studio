use std::collections::BTreeMap;

use axum::http::StatusCode;
use futures::TryStreamExt;
use serde_json::{Value, json};
use studio_ports::inference::{
    ChatMessage, Finish, FinishReason, InferenceBackend, InferenceError, Role, Sampling,
    StreamEvent, Thinking, Tier, ToolCall, ToolCallDelta, ToolChatError, ToolChatMessage,
    ToolChatRequest, ToolChoice, ToolDefinition, ToolFinish, ToolFinishReason, ToolStreamEvent,
    Usage,
};

use crate::support::{Next, TestResult, chat_request, model, started};

const RECORDED_TOOL_CALL: &str = include_str!("fixtures/tool_call_stream.sse");
const RECORDED_PARALLEL_CALLS: &str = include_str!("fixtures/parallel_tool_calls_stream.sse");
const READ_FILE_SCHEMA: &str = r#"{"type":"object","properties":{"path":{"type":"string"},"limit":{"type":"integer","minimum":1}},"required":["path"]}"#;
const TOOLS_OFF: &str =
    "\"auto\" tool choice requires --enable-auto-tool-choice and --tool-call-parser to be set";

fn said(role: Role, content: &str) -> ToolChatMessage {
    ToolChatMessage::Text(ChatMessage {
        role,
        content: content.to_owned(),
        images: Vec::new(),
    })
}

fn read_file() -> ToolDefinition {
    ToolDefinition {
        name: "read_file".to_owned(),
        description: Some("Reads a file from the project.".to_owned()),
        parameters: Some(READ_FILE_SCHEMA.to_owned()),
        strict: None,
    }
}

fn asking(
    messages: Vec<ToolChatMessage>,
    tools: Vec<ToolDefinition>,
) -> TestResult<ToolChatRequest> {
    Ok(ToolChatRequest {
        model: model("student-chat")?,
        messages,
        max_tokens: 256.try_into()?,
        thinking: Thinking::ModelDefault,
        tools,
        tool_choice: None,
        parallel_tool_calls: None,
        sampling: Sampling::default(),
        user: None,
    })
}

fn calls_of(events: &[ToolStreamEvent]) -> Vec<ToolCall> {
    let mut calls: BTreeMap<u32, ToolCall> = BTreeMap::new();
    for event in events {
        if let ToolStreamEvent::ToolCall(piece) = event {
            let call = calls.entry(piece.index).or_insert_with(|| ToolCall {
                id: String::new(),
                name: String::new(),
                arguments: String::new(),
            });
            if let Some(id) = &piece.id {
                call.id.clone_from(id);
            }
            if let Some(name) = &piece.name {
                call.name.clone_from(name);
            }
            call.arguments.push_str(&piece.arguments);
        }
    }
    calls.into_values().collect()
}

#[tokio::test]
async fn sends_the_tools_the_choice_and_the_whole_history_to_the_router() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    let mut request = asking(
        vec![
            said(Role::System, "You are a coding agent."),
            said(Role::User, "What does the README say?"),
            ToolChatMessage::Calls {
                content: String::new(),
                calls: vec![ToolCall {
                    id: "call-7".to_owned(),
                    name: "read_file".to_owned(),
                    arguments: r#"{"path": "README.md"}"#.to_owned(),
                }],
            },
            ToolChatMessage::Result {
                call_id: "call-7".to_owned(),
                content: "# REVA AI Studio".to_owned(),
            },
        ],
        vec![
            read_file(),
            ToolDefinition {
                name: "list_files".to_owned(),
                description: None,
                parameters: None,
                strict: Some(true),
            },
        ],
    )?;
    request.tool_choice = Some(ToolChoice::Function("read_file".to_owned()));
    request.parallel_tool_calls = Some(false);

    router
        .chat_with_tools(Tier::Student, request)
        .await?
        .try_collect::<Vec<_>>()
        .await?;

    let bodies = mock.chat_bodies();
    let raw = bodies.last().ok_or("no chat request reached the router")?;
    let sent: Value = serde_json::from_str(raw)?;
    assert_eq!(
        sent,
        json!({
            "model": "student-chat",
            "messages": [
                { "role": "system", "content": "You are a coding agent." },
                { "role": "user", "content": "What does the README say?" },
                {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call-7",
                        "type": "function",
                        "function": { "name": "read_file", "arguments": "{\"path\": \"README.md\"}" }
                    }]
                },
                { "role": "tool", "content": "# REVA AI Studio", "tool_call_id": "call-7" }
            ],
            "max_tokens": 256,
            "stream": true,
            "stream_options": { "include_usage": true },
            "tools": [
                {
                    "type": "function",
                    "function": {
                        "name": "read_file",
                        "description": "Reads a file from the project.",
                        "parameters": serde_json::from_str::<Value>(READ_FILE_SCHEMA)?
                    }
                },
                { "type": "function", "function": { "name": "list_files", "strict": true } }
            ],
            "tool_choice": { "type": "function", "function": { "name": "read_file" } },
            "parallel_tool_calls": false
        })
    );
    assert!(raw.contains(READ_FILE_SCHEMA), "{raw}");
    Ok(())
}

#[tokio::test]
async fn a_request_without_tools_or_a_choice_names_neither() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    let mut request = asking(vec![said(Role::User, "Hello")], Vec::new())?;
    request.thinking = Thinking::Off;

    router
        .chat_with_tools(Tier::Student, request)
        .await?
        .try_collect::<Vec<_>>()
        .await?;

    let bodies = mock.chat_bodies();
    let sent: Value = serde_json::from_str(bodies.last().ok_or("nothing was sent")?)?;
    for absent in ["tools", "tool_choice", "parallel_tool_calls"] {
        assert_eq!(sent.get(absent), None, "{sent}");
    }
    assert_eq!(
        sent["chat_template_kwargs"],
        json!({ "enable_thinking": false })
    );
    Ok(())
}

#[tokio::test]
async fn reads_a_tool_call_whose_arguments_arrive_in_pieces_and_keeps_the_thinking_apart()
-> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.next_answer(Next::Replay(RECORDED_TOOL_CALL));

    let events: Vec<ToolStreamEvent> = router
        .chat_with_tools(
            Tier::Student,
            asking(
                vec![said(Role::User, "Clone the repository.")],
                vec![read_file()],
            )?,
        )
        .await?
        .try_collect()
        .await?;

    let piece = |id: Option<&str>, name: Option<&str>, arguments: &str| {
        ToolStreamEvent::ToolCall(ToolCallDelta {
            index: 0,
            id: id.map(str::to_owned),
            name: name.map(str::to_owned),
            arguments: arguments.to_owned(),
        })
    };
    assert_eq!(
        events,
        vec![
            ToolStreamEvent::Reasoning("The user wants the repository cloned".to_owned()),
            ToolStreamEvent::Reasoning(
                ", so call bash with {\"command\": \"THINKING-ONLY\"} or rather git clone."
                    .to_owned()
            ),
            piece(Some("chatcmpl-tool-4f1c9d"), Some("bash"), ""),
            piece(None, None, "{\"command\": \""),
            piece(None, None, "git clone https://example.org/caf\u{e9}.git"),
            piece(None, None, "\", \"timeout\": 120}"),
            ToolStreamEvent::Finished(ToolFinish {
                reason: ToolFinishReason::ToolCalls,
                usage: Usage {
                    prompt_tokens: 412,
                    completion_tokens: 35,
                },
            }),
        ]
    );
    let calls = calls_of(&events);
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].arguments)?,
        json!({ "command": "git clone https://example.org/caf\u{e9}.git", "timeout": 120 })
    );
    assert!(!calls[0].arguments.contains("THINKING-ONLY"));
    Ok(())
}

#[tokio::test]
async fn keeps_two_calls_made_in_one_answer_apart_by_their_index() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.next_answer(Next::Replay(RECORDED_PARALLEL_CALLS));

    let events: Vec<ToolStreamEvent> = router
        .chat_with_tools(
            Tier::Student,
            asking(
                vec![said(Role::User, "Read both files.")],
                vec![read_file()],
            )?,
        )
        .await?
        .try_collect()
        .await?;

    let text: String = events
        .iter()
        .filter_map(|event| match event {
            ToolStreamEvent::Token(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, "I'll read both files.");
    assert_eq!(
        calls_of(&events),
        vec![
            ToolCall {
                id: "chatcmpl-tool-a1".to_owned(),
                name: "read_file".to_owned(),
                arguments: "{\"path\": \"README.md\"}".to_owned(),
            },
            ToolCall {
                id: "chatcmpl-tool-b2".to_owned(),
                name: "read_file".to_owned(),
                arguments: "{\"path\": \"Cargo.toml\"}".to_owned(),
            },
        ]
    );
    assert!(
        matches!(
            events.last(),
            Some(ToolStreamEvent::Finished(ToolFinish {
                reason: ToolFinishReason::ToolCalls,
                ..
            }))
        ),
        "{events:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_model_server_started_without_tool_calling_is_reported_as_that() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.next_answer(Next::Refuse(StatusCode::BAD_REQUEST, TOOLS_OFF));

    let refused = router
        .chat_with_tools(
            Tier::Student,
            asking(
                vec![said(Role::User, "Read the README.")],
                vec![read_file()],
            )?,
        )
        .await
        .err();

    assert!(
        matches!(
            &refused,
            Some(ToolChatError::NotEnabled { model, detail })
                if model.as_str() == "student-chat" && detail == TOOLS_OFF
        ),
        "{refused:?}"
    );
    Ok(())
}

#[tokio::test]
async fn any_other_refusal_of_a_tool_request_stays_a_plain_refusal() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.next_answer(Next::Refuse(
        StatusCode::BAD_REQUEST,
        "This model's maximum context length is 8192 tokens.",
    ));

    let refused = router
        .chat_with_tools(
            Tier::Student,
            asking(
                vec![said(Role::User, "Read the README.")],
                vec![read_file()],
            )?,
        )
        .await
        .err();

    assert!(
        matches!(
            &refused,
            Some(ToolChatError::Inference(InferenceError::Rejected(detail)))
                if detail.contains("maximum context length")
        ),
        "{refused:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_plain_chat_never_yields_tool_calls_and_ends_as_an_ordinary_answer() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.next_answer(Next::Replay(RECORDED_PARALLEL_CALLS));

    let events: Vec<StreamEvent> = router
        .chat(Tier::Student, chat_request("student-chat", 64)?)
        .await?
        .try_collect()
        .await?;

    assert_eq!(
        events,
        vec![
            StreamEvent::Token("I'll read".to_owned()),
            StreamEvent::Token(" both files.".to_owned()),
            StreamEvent::Finished(Finish {
                reason: FinishReason::Stop,
                usage: Usage {
                    prompt_tokens: 96,
                    completion_tokens: 44,
                },
            }),
        ]
    );
    let bodies = mock.chat_bodies();
    let sent: Value = serde_json::from_str(bodies.last().ok_or("nothing was sent")?)?;
    assert_eq!(sent.get("tools"), None, "{sent}");
    Ok(())
}

const REASONING_THEN_STOP: &str = concat!(
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\n",
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning\":\"Short answer.\"},\"finish_reason\":null}]}\n\n",
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\" Done.\"},\"finish_reason\":null}]}\n\n",
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Yes\"},\"finish_reason\":null}]}\n\n",
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\"},\"finish_reason\":\"stop\",\"stop_reason\":\"END\"}]}\n\n",
    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":4,\"total_tokens\":9}}\n\n",
    "data: [DONE]\n\n",
);

#[tokio::test]
async fn sends_the_sampling_choices_and_the_thinking_budget_to_the_router() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    let mut request = asking(vec![said(Role::User, "Say yes.")], Vec::new())?;
    request.sampling = Sampling {
        temperature: Some(0.2),
        top_p: Some(0.9),
        top_k: Some(20),
        stop: vec!["END".to_owned()],
        seed: Some(7),
        response_format: Some(r#"{"type":"json_object"}"#.to_owned()),
        thinking_budget: 512.try_into().ok(),
    };

    router
        .chat_with_tools(Tier::Student, request)
        .await?
        .try_collect::<Vec<_>>()
        .await?;

    let bodies = mock.chat_bodies();
    let sent: Value = serde_json::from_str(bodies.last().ok_or("no chat reached the router")?)?;
    assert_eq!(sent["temperature"], json!(0.2));
    assert_eq!(sent["top_p"], json!(0.9));
    assert_eq!(sent["top_k"], json!(20));
    assert_eq!(sent["stop"], json!(["END"]));
    assert_eq!(sent["seed"], json!(7));
    assert_eq!(sent["response_format"], json!({ "type": "json_object" }));
    assert_eq!(sent["thinking_token_budget"], json!(512));
    Ok(())
}

#[tokio::test]
async fn reads_reasoning_under_either_name_and_an_answer_ended_by_a_stop_sequence() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.next_answer(Next::Replay(REASONING_THEN_STOP));

    let events: Vec<ToolStreamEvent> = router
        .chat_with_tools(
            Tier::Student,
            asking(vec![said(Role::User, "Say yes.")], Vec::new())?,
        )
        .await?
        .try_collect()
        .await?;

    assert_eq!(
        events,
        vec![
            ToolStreamEvent::Reasoning("Short answer.".to_owned()),
            ToolStreamEvent::Reasoning(" Done.".to_owned()),
            ToolStreamEvent::Token("Yes".to_owned()),
            ToolStreamEvent::Finished(ToolFinish {
                reason: ToolFinishReason::StopSequence,
                usage: Usage {
                    prompt_tokens: 5,
                    completion_tokens: 4,
                },
            }),
        ]
    );
    Ok(())
}
