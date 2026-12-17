use std::time::{Duration, Instant};

use futures::StreamExt;
use reqwest::header::{self, HeaderValue};
use serde::Serialize;
use serde_json::Value;
use url::Url;

use crate::drill::DrillError;
use crate::events::EventStream;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MESSAGE_LIMIT: usize = 200;
const CONTEXT_MARKERS: [&str; 3] = ["context length", "context_length", "context window"];

pub struct Endpoint {
    http: reqwest::Client,
    url: Url,
    bearer: HeaderValue,
    timeout: Duration,
}

#[derive(Debug, Default)]
pub struct Answer {
    pub first_token: Duration,
    pub total: Duration,
    pub prompt_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub pieces: u64,
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
}

#[derive(Debug, Default, Clone)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug)]
pub enum Failure {
    Status { status: u16, message: String },
    ContextLength(String),
    Timeout,
    Unreachable,
    Stream(String),
    Empty,
}

impl Failure {
    pub fn kind(&self) -> String {
        match self {
            Self::Status { status, .. } => format!("http {status}"),
            Self::ContextLength(_) => "context length".to_owned(),
            Self::Timeout => "timeout".to_owned(),
            Self::Unreachable => "unreachable".to_owned(),
            Self::Stream(_) => "stream error".to_owned(),
            Self::Empty => "empty answer".to_owned(),
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Status { message, .. } | Self::ContextLength(message) | Self::Stream(message) => {
                message
            }
            Self::Timeout => "no complete answer within the request timeout",
            Self::Unreachable => "the endpoint could not be reached",
            Self::Empty => "the answer held no text, reasoning or tool call",
        }
    }
}

impl Endpoint {
    pub fn new(base: &Url, bearer: HeaderValue, timeout: Duration) -> Result<Self, DrillError> {
        let mut url = base.clone();
        if !url.path().ends_with('/') {
            url.set_path(&format!("{}/", url.path()));
        }
        let url = url
            .join("chat/completions")
            .map_err(|e| DrillError::Setup(format!("{base} is not a usable base URL: {e}")))?;
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|e| DrillError::Setup(e.to_string()))?;
        Ok(Self {
            http,
            url,
            bearer,
            timeout,
        })
    }

    pub async fn ask(&self, body: &impl Serialize) -> Result<Answer, Failure> {
        tokio::time::timeout(self.timeout, self.stream(body))
            .await
            .unwrap_or(Err(Failure::Timeout))
    }

    async fn stream(&self, body: &impl Serialize) -> Result<Answer, Failure> {
        let started = Instant::now();
        let response = self
            .http
            .post(self.url.clone())
            .header(header::AUTHORIZATION, self.bearer.clone())
            .json(body)
            .send()
            .await
            .map_err(|error| broken(&error))?;
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(refusal(status.as_u16(), &text));
        }
        let mut chunks = response.bytes_stream();
        let mut events = EventStream::default();
        let mut answer = Answer::default();
        let mut first = None;
        while let Some(chunk) = chunks.next().await {
            let chunk = chunk.map_err(|error| broken(&error))?;
            for event in events.push(&chunk) {
                if event.data == "[DONE]" {
                    answer.first_token = first.ok_or(Failure::Empty)?;
                    answer.total = started.elapsed();
                    return Ok(answer);
                }
                let Ok(piece) = serde_json::from_str::<Value>(&event.data) else {
                    continue;
                };
                if piece.get("error").is_some() {
                    return Err(in_stream(&event.data));
                }
                if answer.take(&piece) && first.is_none() {
                    first = Some(started.elapsed());
                }
            }
        }
        Err(Failure::Stream("the stream ended before [DONE]".to_owned()))
    }
}

impl Answer {
    fn take(&mut self, piece: &Value) -> bool {
        if let Some(usage) = piece.get("usage").filter(|usage| usage.is_object()) {
            self.prompt_tokens = usage["prompt_tokens"].as_u64();
            self.output_tokens = usage["completion_tokens"].as_u64();
        }
        let Some(delta) = piece.pointer("/choices/0/delta") else {
            return false;
        };
        let text = |key: &str| delta[key].as_str().filter(|text| !text.is_empty());
        let mut produced = text("reasoning_content").is_some() || text("reasoning").is_some();
        if let Some(content) = text("content") {
            self.content.push_str(content);
            produced = true;
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            let index = call["index"]
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .unwrap_or(0);
            if self.tool_calls.len() <= index {
                self.tool_calls.resize_with(index + 1, ToolCall::default);
            }
            let slot = &mut self.tool_calls[index];
            if let Some(id) = call["id"].as_str() {
                id.clone_into(&mut slot.id);
            }
            if let Some(name) = call["function"]["name"].as_str() {
                slot.name.push_str(name);
            }
            if let Some(arguments) = call["function"]["arguments"].as_str() {
                slot.arguments.push_str(arguments);
            }
            produced = true;
        }
        if produced {
            self.pieces += 1;
        }
        produced
    }
}

fn broken(error: &reqwest::Error) -> Failure {
    if error.is_timeout() {
        Failure::Timeout
    } else if error.is_connect() {
        Failure::Unreachable
    } else {
        Failure::Stream("the connection broke before the answer ended".to_owned())
    }
}

fn refusal(status: u16, text: &str) -> Failure {
    let message = message_in(text);
    if about_context(text) {
        Failure::ContextLength(message)
    } else {
        Failure::Status { status, message }
    }
}

fn in_stream(data: &str) -> Failure {
    let message = message_in(data);
    if about_context(data) {
        Failure::ContextLength(message)
    } else {
        Failure::Stream(message)
    }
}

fn about_context(text: &str) -> bool {
    let lower = text.to_lowercase();
    CONTEXT_MARKERS.iter().any(|marker| lower.contains(marker))
}

fn message_in(text: &str) -> String {
    let message = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|body| {
            ["/error/message", "/message", "/detail"]
                .into_iter()
                .find_map(|pointer| {
                    body.pointer(pointer)
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
        })
        .unwrap_or_else(|| text.to_owned());
    message.chars().take(MESSAGE_LIMIT).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Answer, Failure, in_stream, refusal};

    #[test]
    fn joins_a_tool_call_sent_in_fragments() {
        let mut answer = Answer::default();

        let role = answer.take(&json!({ "choices": [{ "delta": { "role": "assistant" } }] }));
        let opened = answer.take(&json!({ "choices": [{ "delta": { "tool_calls": [
            { "index": 0, "id": "call-1", "function": { "name": "read_file", "arguments": "{\"pa" } }
        ] } }] }));
        answer.take(&json!({ "choices": [{ "delta": { "tool_calls": [
            { "index": 0, "function": { "arguments": "th\":\"a.py\"}" } }
        ] } }] }));
        answer.take(
            &json!({ "choices": [], "usage": { "prompt_tokens": 900, "completion_tokens": 12 } }),
        );

        assert!(!role);
        assert!(opened);
        assert_eq!(answer.tool_calls.len(), 1);
        assert_eq!(answer.tool_calls[0].id, "call-1");
        assert_eq!(answer.tool_calls[0].name, "read_file");
        assert_eq!(answer.tool_calls[0].arguments, "{\"path\":\"a.py\"}");
        assert_eq!(
            (answer.prompt_tokens, answer.output_tokens),
            (Some(900), Some(12))
        );
        assert_eq!(answer.pieces, 2);
    }

    #[test]
    fn counts_reasoning_as_the_first_token() {
        let mut answer = Answer::default();

        let produced = answer
            .take(&json!({ "choices": [{ "delta": { "reasoning_content": "Let me look." } }] }));

        assert!(produced);
        assert!(answer.content.is_empty());
    }

    #[test]
    fn tells_a_context_length_refusal_from_other_refusals() {
        let too_long = refusal(
            400,
            r#"{"error":{"message":"This model's maximum context length is 131072 tokens. However, you requested 140000 tokens.","code":400}}"#,
        );
        let busy = refusal(503, r#"{"detail":"no worker free"}"#);
        let cut = in_stream(r#"{"error":{"message":"engine died"}}"#);

        assert!(matches!(too_long, Failure::ContextLength(_)));
        assert_eq!(too_long.kind(), "context length");
        assert_eq!(busy.kind(), "http 503");
        assert_eq!(busy.message(), "no worker free");
        assert_eq!(cut.kind(), "stream error");
    }
}
