use std::collections::BTreeMap;

use axum::Json;
use axum::http::{HeaderName, HeaderValue};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures::{StreamExt, stream};
use serde::Serialize;
use studio_ports::inference::{
    InferenceError, ToolCallDelta, ToolFinish, ToolFinishReason, ToolStreamEvent, Usage,
};
use uuid::Uuid;

use crate::error::{OpenAiDetail, OpenAiError};
use crate::service::Answer;

const BUFFERING_HEADER: HeaderName = HeaderName::from_static("x-accel-buffering");
const FUNCTION: &str = "function";
const NO_ARGUMENTS: &str = "{}";

#[derive(Serialize)]
struct ChatCompletion<'a> {
    id: &'a str,
    object: &'static str,
    created: i64,
    model: &'a str,
    choices: [Choice; 1],
    usage: UsageBody,
}

#[derive(Serialize)]
struct Choice {
    index: u32,
    message: AssistantMessage,
    finish_reason: &'static str,
}

#[derive(Serialize)]
struct AssistantMessage {
    role: &'static str,
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_content: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tool_calls: Vec<CallBody>,
}

#[derive(Serialize)]
struct CallBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    kind: Option<&'static str>,
    function: FunctionBody,
}

#[derive(Serialize)]
struct FunctionBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    arguments: String,
}

#[derive(Serialize)]
struct Chunk<'a> {
    id: &'a str,
    object: &'static str,
    created: i64,
    model: &'a str,
    choices: Vec<ChunkChoice<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage: Option<UsageBody>,
}

#[derive(Serialize)]
struct ChunkChoice<'a> {
    index: u32,
    delta: Delta<'a>,
    finish_reason: Option<&'static str>,
}

#[derive(Default, Serialize)]
struct Delta<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_content: Option<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tool_calls: Vec<CallBody>,
}

#[derive(Serialize)]
struct TextCompletion<'a> {
    id: &'a str,
    object: &'static str,
    created: i64,
    model: &'a str,
    choices: Vec<TextChoice<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage: Option<UsageBody>,
}

#[derive(Serialize)]
struct TextChoice<'a> {
    index: u32,
    text: &'a str,
    logprobs: Option<()>,
    finish_reason: Option<&'static str>,
}

#[derive(Serialize)]
struct UsageBody {
    #[serde(rename = "prompt_tokens")]
    prompt: u32,
    #[serde(rename = "completion_tokens")]
    completion: u32,
    #[serde(rename = "total_tokens")]
    total: u32,
}

impl From<Usage> for UsageBody {
    fn from(usage: Usage) -> Self {
        Self {
            prompt: usage.prompt_tokens,
            completion: usage.completion_tokens,
            total: usage.prompt_tokens.saturating_add(usage.completion_tokens),
        }
    }
}

#[derive(Serialize)]
struct ErrorChunk {
    error: OpenAiDetail,
}

#[derive(Default)]
struct Calls {
    open: BTreeMap<u32, Call>,
}

#[derive(Default)]
struct Call {
    id: Option<String>,
    name: Option<String>,
    arguments: String,
    announced: bool,
}

impl Calls {
    fn take(&mut self, piece: ToolCallDelta) -> Option<CallBody> {
        let call = self.open.entry(piece.index).or_default();
        if call.id.is_none() {
            call.id = piece.id;
        }
        if call.name.is_none() {
            call.name = piece.name;
        }
        call.arguments.push_str(&piece.arguments);
        if call.announced {
            return (!piece.arguments.is_empty()).then_some(CallBody {
                index: Some(piece.index),
                id: None,
                kind: None,
                function: FunctionBody {
                    name: None,
                    arguments: piece.arguments,
                },
            });
        }
        let name = call.name.clone()?;
        call.announced = true;
        Some(CallBody {
            index: Some(piece.index),
            id: Some(call.id.get_or_insert_with(new_call_id).clone()),
            kind: Some(FUNCTION),
            function: FunctionBody {
                name: Some(name),
                arguments: call.arguments.clone(),
            },
        })
    }

    fn without_arguments(&self) -> Vec<CallBody> {
        self.open
            .iter()
            .filter(|(_, call)| call.announced && call.arguments.trim().is_empty())
            .map(|(index, _)| CallBody {
                index: Some(*index),
                id: None,
                kind: None,
                function: FunctionBody {
                    name: None,
                    arguments: NO_ARGUMENTS.to_owned(),
                },
            })
            .collect()
    }

    fn made(&self) -> bool {
        self.open.values().any(|call| call.announced)
    }

    fn nameless(&self) -> bool {
        self.open.values().any(|call| call.name.is_none())
    }

    fn whole(self) -> Vec<CallBody> {
        self.open
            .into_values()
            .filter_map(|call| {
                let name = call.name?;
                Some(CallBody {
                    index: None,
                    id: Some(call.id.unwrap_or_else(new_call_id)),
                    kind: Some(FUNCTION),
                    function: FunctionBody {
                        name: Some(name),
                        arguments: if call.arguments.trim().is_empty() {
                            NO_ARGUMENTS.to_owned()
                        } else {
                            call.arguments
                        },
                    },
                })
            })
            .collect()
    }
}

fn nameless_call() -> InferenceError {
    InferenceError::Interrupted(
        "the model started a tool call without naming the function to call".to_owned(),
    )
}

fn new_call_id() -> String {
    format!("call_{}", Uuid::new_v4().simple())
}

fn completion_id(answer: &Answer) -> String {
    format!("chatcmpl-{}", answer.id.simple())
}

fn finish_reason(finish: ToolFinish, called: bool) -> &'static str {
    match finish.reason {
        ToolFinishReason::Length => "length",
        ToolFinishReason::ToolCalls | ToolFinishReason::Stop if called => "tool_calls",
        ToolFinishReason::ToolCalls | ToolFinishReason::Stop | ToolFinishReason::StopSequence => {
            "stop"
        }
    }
}

pub fn streamed(answer: Answer, usage_chunk: bool) -> Response {
    let id = completion_id(&answer);
    let model = answer.model.as_str().to_owned();
    let created = answer.created.unix_timestamp();
    let mut first = true;
    let mut calls = Calls::default();
    let events = answer.tokens.flat_map(move |event| {
        let chunk = |choices: Vec<ChunkChoice<'_>>, usage: Option<Usage>| {
            Event::default().json_data(Chunk {
                id: &id,
                object: "chat.completion.chunk",
                created,
                model: &model,
                choices,
                usage: usage.map(UsageBody::from),
            })
        };
        let mut part = |delta: Delta<'_>| {
            let role = first.then_some("assistant");
            first = false;
            chunk(
                vec![ChunkChoice {
                    index: 0,
                    delta: Delta { role, ..delta },
                    finish_reason: None,
                }],
                None,
            )
        };
        let events = match event {
            Ok(ToolStreamEvent::Token(text)) => vec![part(Delta {
                content: Some(&text),
                ..Delta::default()
            })],
            Ok(ToolStreamEvent::Reasoning(text)) => vec![part(Delta {
                reasoning_content: Some(&text),
                ..Delta::default()
            })],
            Ok(ToolStreamEvent::ToolCall(piece)) => calls
                .take(piece)
                .map(|call| {
                    part(Delta {
                        tool_calls: vec![call],
                        ..Delta::default()
                    })
                })
                .into_iter()
                .collect(),
            Ok(ToolStreamEvent::Finished(_)) if calls.nameless() => {
                vec![Event::default().json_data(ErrorChunk {
                    error: OpenAiError::from(nameless_call()).detail(),
                })]
            }
            Ok(ToolStreamEvent::Finished(finish)) => {
                let mut last = Vec::new();
                let empty = calls.without_arguments();
                if !empty.is_empty() {
                    last.push(part(Delta {
                        tool_calls: empty,
                        ..Delta::default()
                    }));
                }
                last.push(chunk(
                    vec![ChunkChoice {
                        index: 0,
                        delta: Delta::default(),
                        finish_reason: Some(finish_reason(finish, calls.made())),
                    }],
                    (!usage_chunk).then_some(finish.usage),
                ));
                if usage_chunk {
                    last.push(chunk(Vec::new(), Some(finish.usage)));
                }
                last.push(Ok(Event::default().data("[DONE]")));
                last
            }
            Err(error) => vec![Event::default().json_data(ErrorChunk {
                error: OpenAiError::from(error).detail(),
            })],
        };
        stream::iter(events)
    });
    (
        [(BUFFERING_HEADER, HeaderValue::from_static("no"))],
        Sse::new(events).keep_alive(KeepAlive::default()),
    )
        .into_response()
}

pub async fn collected(answer: Answer) -> Result<Response, OpenAiError> {
    let id = completion_id(&answer);
    let mut tokens = answer.tokens;
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut calls = Calls::default();
    while let Some(event) = tokens.next().await {
        match event? {
            ToolStreamEvent::Token(text) => content.push_str(&text),
            ToolStreamEvent::Reasoning(text) => reasoning.push_str(&text),
            ToolStreamEvent::ToolCall(piece) => {
                calls.take(piece);
            }
            ToolStreamEvent::Finished(_) if calls.nameless() => {
                return Err(nameless_call().into());
            }
            ToolStreamEvent::Finished(finish) => {
                let tool_calls = calls.whole();
                let called = !tool_calls.is_empty();
                return Ok(Json(ChatCompletion {
                    id: &id,
                    object: "chat.completion",
                    created: answer.created.unix_timestamp(),
                    model: answer.model.as_str(),
                    choices: [Choice {
                        index: 0,
                        message: AssistantMessage {
                            role: "assistant",
                            content: (!called || !content.is_empty()).then_some(content),
                            reasoning_content: (!reasoning.is_empty()).then_some(reasoning),
                            tool_calls,
                        },
                        finish_reason: finish_reason(finish, called),
                    }],
                    usage: finish.usage.into(),
                })
                .into_response());
            }
        }
    }
    Err(InferenceError::Interrupted("the answer ended before it was finished".to_owned()).into())
}

fn text_completion_id(answer: &Answer) -> String {
    format!("cmpl-{}", answer.id.simple())
}

fn text_finish(finish: ToolFinish) -> &'static str {
    match finish.reason {
        ToolFinishReason::Length => "length",
        ToolFinishReason::Stop | ToolFinishReason::ToolCalls | ToolFinishReason::StopSequence => {
            "stop"
        }
    }
}

pub fn completion_streamed(answer: Answer, usage_chunk: bool) -> Response {
    let id = text_completion_id(&answer);
    let model = answer.model.as_str().to_owned();
    let created = answer.created.unix_timestamp();
    let events = answer.tokens.flat_map(move |event| {
        let chunk =
            |text: &str, finish: Option<&'static str>, usage: Option<Usage>, empty: bool| {
                Event::default().json_data(TextCompletion {
                    id: &id,
                    object: "text_completion",
                    created,
                    model: &model,
                    choices: if empty {
                        Vec::new()
                    } else {
                        vec![TextChoice {
                            index: 0,
                            text,
                            logprobs: None,
                            finish_reason: finish,
                        }]
                    },
                    usage: usage.map(UsageBody::from),
                })
            };
        let events = match event {
            Ok(ToolStreamEvent::Token(text)) => vec![chunk(&text, None, None, false)],
            Ok(ToolStreamEvent::Reasoning(_) | ToolStreamEvent::ToolCall(_)) => Vec::new(),
            Ok(ToolStreamEvent::Finished(finish)) => {
                let mut last = vec![chunk(
                    "",
                    Some(text_finish(finish)),
                    (!usage_chunk).then_some(finish.usage),
                    false,
                )];
                if usage_chunk {
                    last.push(chunk("", None, Some(finish.usage), true));
                }
                last.push(Ok(Event::default().data("[DONE]")));
                last
            }
            Err(error) => vec![Event::default().json_data(ErrorChunk {
                error: OpenAiError::from(error).detail(),
            })],
        };
        stream::iter(events)
    });
    (
        [(BUFFERING_HEADER, HeaderValue::from_static("no"))],
        Sse::new(events).keep_alive(KeepAlive::default()),
    )
        .into_response()
}

pub async fn completion_collected(answer: Answer) -> Result<Response, OpenAiError> {
    let id = text_completion_id(&answer);
    let mut tokens = answer.tokens;
    let mut text = String::new();
    while let Some(event) = tokens.next().await {
        match event? {
            ToolStreamEvent::Token(piece) => text.push_str(&piece),
            ToolStreamEvent::Reasoning(_) | ToolStreamEvent::ToolCall(_) => {}
            ToolStreamEvent::Finished(finish) => {
                return Ok(Json(TextCompletion {
                    id: &id,
                    object: "text_completion",
                    created: answer.created.unix_timestamp(),
                    model: answer.model.as_str(),
                    choices: vec![TextChoice {
                        index: 0,
                        text: &text,
                        logprobs: None,
                        finish_reason: Some(text_finish(finish)),
                    }],
                    usage: Some(finish.usage.into()),
                })
                .into_response());
            }
        }
    }
    Err(InferenceError::Interrupted("the answer ended before it was finished".to_owned()).into())
}
