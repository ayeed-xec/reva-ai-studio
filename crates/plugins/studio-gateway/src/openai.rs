use std::num::NonZeroU32;
use std::sync::Arc;

use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use studio_plugin::{Caller, PluginState};
use studio_ports::inference::{
    ChatMessage, FinishReason, InferenceError, ModelId, ModelInfo, ModelKind, Role, StreamEvent,
    Usage,
};

use crate::error::{GatewayError, OpenAiDetail, OpenAiError};
use crate::gateway::Gateway;
use crate::service::{self, Answer, Credentials, EmbeddingAsk, Question};
use crate::{store, tiers};

const QUEUE_WAIT_HEADER: HeaderName = HeaderName::from_static("x-studio-queue-wait-ms");
const GRANTED_HEADER: HeaderName = HeaderName::from_static("x-studio-max-tokens");
const BUFFERING_HEADER: HeaderName = HeaderName::from_static("x-accel-buffering");
const OWNER: &str = "reva-ai-studio";

#[derive(Serialize)]
pub struct ModelList {
    object: &'static str,
    data: Vec<ModelCard>,
}

#[derive(Serialize)]
struct ModelCard {
    id: String,
    object: &'static str,
    created: i64,
    owned_by: &'static str,
    kind: &'static str,
}

#[derive(Deserialize)]
pub struct EmbeddingBody {
    model: String,
    input: Value,
    encoding_format: Option<String>,
}

#[derive(Clone, Copy)]
enum Encoding {
    Float,
    Base64,
}

#[derive(Serialize)]
struct EmbeddingList<'a> {
    object: &'static str,
    data: Vec<EmbeddingItem>,
    model: &'a str,
    usage: EmbeddingUsage,
}

#[derive(Serialize)]
struct EmbeddingItem {
    object: &'static str,
    index: usize,
    embedding: Vector,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Vector {
    Float(Vec<f32>),
    Base64(String),
}

#[derive(Serialize)]
struct EmbeddingUsage {
    prompt_tokens: u32,
    total_tokens: u32,
}

#[derive(Deserialize)]
pub struct ChatCompletionBody {
    model: String,
    messages: Vec<MessageBody>,
    max_tokens: Option<u32>,
    max_completion_tokens: Option<u32>,
    #[serde(default)]
    stream: bool,
}

#[derive(Deserialize)]
struct MessageBody {
    role: Speaker,
    content: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Speaker {
    System,
    User,
    Assistant,
}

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
    content: String,
}

#[derive(Serialize)]
struct Chunk<'a> {
    id: &'a str,
    object: &'static str,
    created: i64,
    model: &'a str,
    choices: [ChunkChoice<'a>; 1],
    #[serde(skip_serializing_if = "Option::is_none")]
    usage: Option<UsageBody>,
}

#[derive(Serialize)]
struct ChunkChoice<'a> {
    index: u32,
    delta: Delta<'a>,
    finish_reason: Option<&'static str>,
}

#[derive(Serialize)]
struct Delta<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<&'a str>,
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

pub async fn models(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
) -> Result<Json<ModelList>, OpenAiError> {
    let with_token = lab_token(&headers).is_some();
    let tiers = tiers::reachable(&caller, with_token);
    let off = store::models_off(state.db.pool()).await?;
    let mut served = Vec::new();
    for (_, model) in tiers::offered(&*gateway.inference, tiers, &off).await? {
        if !gateway.private.withheld(&model.id).await? {
            served.push(model);
        }
    }
    if !with_token {
        let owned = gateway.private.owned(caller.user()).await?;
        let mut private: Vec<ModelInfo> = owned
            .into_iter()
            .filter(|id| !served.iter().any(|model| model.id == *id))
            .map(|id| ModelInfo {
                id,
                kind: ModelKind::Chat,
                vision: false,
                context_tokens: None,
            })
            .collect();
        private.append(&mut served);
        served = private;
    }
    Ok(Json(ModelList {
        object: "list",
        data: served
            .into_iter()
            .map(|model| ModelCard {
                id: model.id.as_str().to_owned(),
                object: "model",
                created: 0,
                owned_by: OWNER,
                kind: match model.kind {
                    ModelKind::Chat => "chat",
                    ModelKind::Embedding => "embedding",
                },
            })
            .collect(),
    }))
}

pub async fn embeddings(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    body: Result<Json<EmbeddingBody>, JsonRejection>,
) -> Result<Response, OpenAiError> {
    let Json(body) =
        body.map_err(|rejection| GatewayError::InvalidRequest(rejection.body_text()))?;
    let encoding = encoding(body.encoding_format.as_deref())?;
    let ask = EmbeddingAsk {
        model: ModelId::new(body.model)
            .map_err(|error| GatewayError::InvalidRequest(format!("{error}.")))?,
        inputs: texts(body.input)?,
    };
    let embedded = service::embed(&gateway, &state, &caller, credentials(&headers), ask).await?;
    let queue_wait =
        HeaderValue::from(u64::try_from(embedded.queue_wait.as_millis()).unwrap_or(u64::MAX));
    let mut response = Json(EmbeddingList {
        object: "list",
        data: embedded
            .vectors
            .into_iter()
            .enumerate()
            .map(|(index, vector)| EmbeddingItem {
                object: "embedding",
                index,
                embedding: match encoding {
                    Encoding::Float => Vector::Float(vector.values),
                    Encoding::Base64 => Vector::Base64(
                        STANDARD.encode(
                            vector
                                .values
                                .iter()
                                .flat_map(|value| value.to_le_bytes())
                                .collect::<Vec<u8>>(),
                        ),
                    ),
                },
            })
            .collect(),
        model: embedded.model.as_str(),
        usage: EmbeddingUsage {
            prompt_tokens: embedded.prompt_tokens,
            total_tokens: embedded.prompt_tokens,
        },
    })
    .into_response();
    response.headers_mut().insert(QUEUE_WAIT_HEADER, queue_wait);
    Ok(response)
}

fn encoding(format: Option<&str>) -> Result<Encoding, GatewayError> {
    match format {
        None | Some("float") => Ok(Encoding::Float),
        Some("base64") => Ok(Encoding::Base64),
        Some(other) => Err(GatewayError::InvalidRequest(format!(
            "encoding_format {other:?} is not one the gateway sends; use \"float\" or \"base64\", or leave it out."
        ))),
    }
}

fn texts(input: Value) -> Result<Vec<String>, GatewayError> {
    let refused = || {
        GatewayError::InvalidRequest(
            "input must be a piece of text or a list of texts. Token ids are not accepted; send the text itself.".to_owned(),
        )
    };
    match input {
        Value::String(text) => Ok(vec![text]),
        Value::Array(items) => items
            .into_iter()
            .map(|item| match item {
                Value::String(text) => Ok(text),
                _ => Err(refused()),
            })
            .collect(),
        _ => Err(refused()),
    }
}

pub async fn chat_completions(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    body: Result<Json<ChatCompletionBody>, JsonRejection>,
) -> Result<Response, OpenAiError> {
    let Json(body) =
        body.map_err(|rejection| GatewayError::InvalidRequest(rejection.body_text()))?;
    let stream = body.stream;
    let answer = service::answer(
        &gateway,
        &state,
        &caller,
        credentials(&headers),
        question(body)?,
    )
    .await?;
    let queue_wait = HeaderValue::from(
        u64::try_from(answer.tokens.queue_wait().as_millis()).unwrap_or(u64::MAX),
    );
    let granted = HeaderValue::from(answer.granted.get());
    let mut response = if stream {
        streamed(answer)
    } else {
        collected(answer).await?
    };
    response.headers_mut().insert(QUEUE_WAIT_HEADER, queue_wait);
    response.headers_mut().insert(GRANTED_HEADER, granted);
    Ok(response)
}

fn lab_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(service::lab_token_of)
}

fn credentials(headers: &HeaderMap) -> Credentials<'_> {
    let authorization = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    Credentials {
        lab_token: authorization.and_then(service::lab_token_of),
        access_key: authorization.and_then(service::access_key_of),
    }
}

fn question(body: ChatCompletionBody) -> Result<Question, GatewayError> {
    let model = ModelId::new(body.model)
        .map_err(|error| GatewayError::InvalidRequest(format!("{error}.")))?;
    if body.messages.is_empty() {
        return Err(GatewayError::InvalidRequest(
            "The conversation has no messages. Send at least one user message.".to_owned(),
        ));
    }
    let requested = match body.max_completion_tokens.or(body.max_tokens) {
        None => None,
        Some(limit) => Some(NonZeroU32::new(limit).ok_or_else(|| {
            GatewayError::InvalidRequest(
                "max_tokens must be at least 1; leave it out to get this lab's full allowance."
                    .to_owned(),
            )
        })?),
    };
    Ok(Question {
        model,
        messages: body
            .messages
            .into_iter()
            .map(|message| ChatMessage {
                role: match message.role {
                    Speaker::System => Role::System,
                    Speaker::User => Role::User,
                    Speaker::Assistant => Role::Assistant,
                },
                content: message.content,
                images: Vec::new(),
            })
            .collect(),
        requested,
    })
}

fn completion_id(answer: &Answer) -> String {
    format!("chatcmpl-{}", answer.id.simple())
}

fn finish_reason(reason: FinishReason) -> &'static str {
    match reason {
        FinishReason::Stop => "stop",
        FinishReason::Length => "length",
    }
}

fn streamed(answer: Answer) -> Response {
    let id = completion_id(&answer);
    let model = answer.model.as_str().to_owned();
    let created = answer.created.unix_timestamp();
    let mut first = true;
    let events = answer.tokens.flat_map(move |event| {
        let chunk = |delta: Delta<'_>, finish: Option<&'static str>, usage: Option<Usage>| {
            Event::default().json_data(Chunk {
                id: &id,
                object: "chat.completion.chunk",
                created,
                model: &model,
                choices: [ChunkChoice {
                    index: 0,
                    delta,
                    finish_reason: finish,
                }],
                usage: usage.map(UsageBody::from),
            })
        };
        let events = match event {
            Ok(StreamEvent::Token(text)) => {
                let role = first.then_some("assistant");
                first = false;
                vec![chunk(
                    Delta {
                        role,
                        content: Some(&text),
                    },
                    None,
                    None,
                )]
            }
            Ok(StreamEvent::Finished(finish)) => vec![
                chunk(
                    Delta {
                        role: None,
                        content: None,
                    },
                    Some(finish_reason(finish.reason)),
                    Some(finish.usage),
                ),
                Ok(Event::default().data("[DONE]")),
            ],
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

async fn collected(answer: Answer) -> Result<Response, OpenAiError> {
    let id = completion_id(&answer);
    let mut tokens = answer.tokens;
    let mut content = String::new();
    while let Some(event) = tokens.next().await {
        match event? {
            StreamEvent::Token(text) => content.push_str(&text),
            StreamEvent::Finished(finish) => {
                return Ok(Json(ChatCompletion {
                    id: &id,
                    object: "chat.completion",
                    created: answer.created.unix_timestamp(),
                    model: answer.model.as_str(),
                    choices: [Choice {
                        index: 0,
                        message: AssistantMessage {
                            role: "assistant",
                            content,
                        },
                        finish_reason: finish_reason(finish.reason),
                    }],
                    usage: finish.usage.into(),
                })
                .into_response());
            }
        }
    }
    Err(InferenceError::Interrupted("the answer ended before it was finished".to_owned()).into())
}
