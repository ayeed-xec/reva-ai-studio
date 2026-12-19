use std::collections::BTreeMap;
use std::time::Duration;

use axum::Json;
use axum::http::{HeaderName, HeaderValue};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures::{StreamExt, stream};
use serde::Serialize;
use serde_json::{Map, Value, json};
use studio_ports::inference::{
    InferenceError, ToolCallDelta, ToolFinish, ToolFinishReason, ToolStreamEvent, Usage,
};
use uuid::Uuid;

use crate::error::AnthropicError;
use crate::service::Answer;

const BUFFERING_HEADER: HeaderName = HeaderName::from_static("x-accel-buffering");
const PING_EVERY: Duration = Duration::from_secs(15);

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Block {
    Thinking {
        thinking: String,
        signature: String,
    },
    Text {
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
}

#[derive(Serialize)]
struct Message<'a> {
    id: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    role: &'static str,
    content: Vec<Block>,
    model: &'a str,
    stop_reason: Option<&'static str>,
    stop_sequence: Option<String>,
    usage: UsageBody,
}

#[derive(Serialize)]
struct UsageBody {
    input_tokens: u32,
    output_tokens: u32,
}

impl From<Usage> for UsageBody {
    fn from(usage: Usage) -> Self {
        Self {
            input_tokens: usage.prompt_tokens,
            output_tokens: usage.completion_tokens,
        }
    }
}

#[derive(Default)]
struct Call {
    id: Option<String>,
    name: Option<String>,
    arguments: String,
    block: Option<u32>,
}

impl Call {
    fn absorb(&mut self, piece: &ToolCallDelta) {
        if self.id.is_none() {
            self.id.clone_from(&piece.id);
        }
        if self.name.is_none() {
            self.name.clone_from(&piece.name);
        }
    }

    fn id(&mut self) -> String {
        self.id
            .get_or_insert_with(|| format!("toolu_{}", Uuid::new_v4().simple()))
            .clone()
    }
}

fn message_id(answer: &Answer) -> String {
    format!("msg_{}", answer.id.simple())
}

fn stop_reason(
    finish: ToolFinish,
    called: bool,
    stops: &[String],
) -> (&'static str, Option<String>) {
    match finish.reason {
        ToolFinishReason::Length => ("max_tokens", None),
        ToolFinishReason::StopSequence => (
            "stop_sequence",
            match stops {
                [only] => Some(only.clone()),
                _ => None,
            },
        ),
        ToolFinishReason::ToolCalls | ToolFinishReason::Stop if called => ("tool_use", None),
        ToolFinishReason::ToolCalls | ToolFinishReason::Stop => ("end_turn", None),
    }
}

fn nameless_call() -> InferenceError {
    InferenceError::Interrupted(
        "the model started a tool call without naming the function to call".to_owned(),
    )
}

fn input_of(name: &str, arguments: &str) -> Result<Value, InferenceError> {
    if arguments.trim().is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    match serde_json::from_str::<Value>(arguments) {
        Ok(input @ Value::Object(_)) => Ok(input),
        _ => Err(InferenceError::Interrupted(format!(
            "the model wrote arguments for {name} that are not a JSON object"
        ))),
    }
}

pub async fn collected(answer: Answer, stops: &[String]) -> Result<Response, AnthropicError> {
    let id = message_id(&answer);
    let mut tokens = answer.tokens;
    let mut blocks: Vec<Block> = Vec::new();
    let mut calls: BTreeMap<u32, Call> = BTreeMap::new();
    while let Some(event) = tokens.next().await {
        match event? {
            ToolStreamEvent::Reasoning(text) => match blocks.last_mut() {
                Some(Block::Thinking { thinking, .. }) => thinking.push_str(&text),
                _ => blocks.push(Block::Thinking {
                    thinking: text,
                    signature: String::new(),
                }),
            },
            ToolStreamEvent::Token(text) => match blocks.last_mut() {
                Some(Block::Text { text: said }) => said.push_str(&text),
                _ => blocks.push(Block::Text { text }),
            },
            ToolStreamEvent::ToolCall(piece) => {
                let call = calls.entry(piece.index).or_default();
                call.absorb(&piece);
                call.arguments.push_str(&piece.arguments);
            }
            ToolStreamEvent::Finished(finish) => {
                let called = !calls.is_empty();
                for mut call in calls.into_values() {
                    let id = call.id();
                    let name = call.name.ok_or_else(nameless_call)?;
                    let input = input_of(&name, &call.arguments)?;
                    blocks.push(Block::ToolUse { id, name, input });
                }
                let (reason, sequence) = stop_reason(finish, called, stops);
                return Ok(Json(Message {
                    id: &id,
                    kind: "message",
                    role: "assistant",
                    content: blocks,
                    model: answer.model.as_str(),
                    stop_reason: Some(reason),
                    stop_sequence: sequence,
                    usage: finish.usage.into(),
                })
                .into_response());
            }
        }
    }
    Err(InferenceError::Interrupted("the answer ended before it was finished".to_owned()).into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Thinking,
    Text,
    Tool(u32),
}

struct Streaming {
    next: u32,
    open: Option<(Open, u32)>,
    calls: BTreeMap<u32, Call>,
    stops: Vec<String>,
}

type Sent = Result<Event, axum::Error>;

fn event(name: &'static str, data: &Value) -> Sent {
    Event::default().event(name).json_data(data)
}

impl Streaming {
    fn close(&mut self, out: &mut Vec<Sent>) {
        if let Some((_, index)) = self.open.take() {
            out.push(event(
                "content_block_stop",
                &json!({ "type": "content_block_stop", "index": index }),
            ));
        }
    }

    fn start(&mut self, open: Open, block: &Value, out: &mut Vec<Sent>) -> u32 {
        self.close(out);
        let index = self.next;
        self.next = self.next.saturating_add(1);
        self.open = Some((open, index));
        out.push(event(
            "content_block_start",
            &json!({ "type": "content_block_start", "index": index, "content_block": block }),
        ));
        index
    }

    fn delta(index: u32, delta: &Value) -> Sent {
        event(
            "content_block_delta",
            &json!({ "type": "content_block_delta", "index": index, "delta": delta }),
        )
    }

    fn said(&mut self, open: Open, text: &str) -> Vec<Sent> {
        let mut out = Vec::new();
        let index = match self.open {
            Some((current, index)) if current == open => index,
            _ => {
                let block = match open {
                    Open::Thinking => {
                        json!({ "type": "thinking", "thinking": "", "signature": "" })
                    }
                    _ => json!({ "type": "text", "text": "" }),
                };
                self.start(open, &block, &mut out)
            }
        };
        out.push(Self::delta(
            index,
            &match open {
                Open::Thinking => json!({ "type": "thinking_delta", "thinking": text }),
                _ => json!({ "type": "text_delta", "text": text }),
            },
        ));
        out
    }

    fn called(&mut self, piece: &ToolCallDelta) -> Vec<Sent> {
        let mut out = Vec::new();
        let open = self.open;
        let call = self.calls.entry(piece.index).or_default();
        call.absorb(piece);
        if let Some(block) = call.block {
            if open != Some((Open::Tool(piece.index), block)) {
                return vec![failure(InferenceError::Interrupted(
                    "the model went back to a tool call it had finished".to_owned(),
                ))];
            }
            if !piece.arguments.is_empty() {
                out.push(Self::delta(
                    block,
                    &json!({ "type": "input_json_delta", "partial_json": piece.arguments }),
                ));
            }
            return out;
        }
        call.arguments.push_str(&piece.arguments);
        let Some(name) = call.name.clone() else {
            return out;
        };
        let id = call.id();
        let pending = std::mem::take(&mut call.arguments);
        let block = self.start(
            Open::Tool(piece.index),
            &json!({ "type": "tool_use", "id": id, "name": name, "input": {} }),
            &mut out,
        );
        if let Some(call) = self.calls.get_mut(&piece.index) {
            call.block = Some(block);
        }
        if !pending.is_empty() {
            out.push(Self::delta(
                block,
                &json!({ "type": "input_json_delta", "partial_json": pending }),
            ));
        }
        out
    }

    fn finished(&mut self, finish: ToolFinish) -> Vec<Sent> {
        if self.calls.values().any(|call| call.name.is_none()) {
            return vec![failure(nameless_call())];
        }
        let mut out = Vec::new();
        self.close(&mut out);
        let (reason, sequence) = stop_reason(finish, !self.calls.is_empty(), &self.stops);
        out.push(event(
            "message_delta",
            &json!({
                "type": "message_delta",
                "delta": { "stop_reason": reason, "stop_sequence": sequence },
                "usage": {
                    "input_tokens": finish.usage.prompt_tokens,
                    "output_tokens": finish.usage.completion_tokens
                }
            }),
        ));
        out.push(event("message_stop", &json!({ "type": "message_stop" })));
        out
    }
}

fn failure(error: InferenceError) -> Sent {
    Event::default()
        .event("error")
        .json_data(AnthropicError::from(error).body())
}

pub fn streamed(answer: Answer, stops: Vec<String>) -> Response {
    let id = message_id(&answer);
    let start = json!({
        "type": "message_start",
        "message": {
            "id": id,
            "type": "message",
            "role": "assistant",
            "content": [],
            "model": answer.model.as_str(),
            "stop_reason": null,
            "stop_sequence": null,
            "usage": { "input_tokens": 0, "output_tokens": 0 }
        }
    });
    let mut state = Streaming {
        next: 0,
        open: None,
        calls: BTreeMap::new(),
        stops,
    };
    let opening = stream::iter([
        event("message_start", &start),
        event("ping", &json!({ "type": "ping" })),
    ]);
    let events = answer.tokens.flat_map(move |event| {
        stream::iter(match event {
            Ok(ToolStreamEvent::Reasoning(text)) => state.said(Open::Thinking, &text),
            Ok(ToolStreamEvent::Token(text)) => state.said(Open::Text, &text),
            Ok(ToolStreamEvent::ToolCall(piece)) => state.called(&piece),
            Ok(ToolStreamEvent::Finished(finish)) => state.finished(finish),
            Err(error) => vec![failure(error)],
        })
    });
    let ping = Event::default().event("ping").data(r#"{"type": "ping"}"#);
    (
        [(BUFFERING_HEADER, HeaderValue::from_static("no"))],
        Sse::new(opening.chain(events))
            .keep_alive(KeepAlive::new().interval(PING_EVERY).event(ping)),
    )
        .into_response()
}
