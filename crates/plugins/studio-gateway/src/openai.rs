mod reply;
pub(crate) mod request;

use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, post};
use axum::{Extension, Json};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use studio_plugin::{Caller, PluginState};
use studio_ports::inference::{ModelId, ModelInfo, ModelKind};

use self::request::{ChatCompletionBody, CompletionBody};
use crate::error::{GatewayError, OpenAiError};
use crate::gateway::Gateway;
use crate::service::{self, Credentials, EmbeddingAsk};
use crate::tools::{Limits, MAX_BODY_BYTES};
use crate::{store, tiers};

const QUEUE_WAIT_HEADER: HeaderName = HeaderName::from_static("x-studio-queue-wait-ms");
const GRANTED_HEADER: HeaderName = HeaderName::from_static("x-studio-max-tokens");
const OWNER: &str = "reva-ai-studio";
const API_KEY_HEADER: HeaderName = HeaderName::from_static("x-api-key");
const LISTED_AT: &str = "1970-01-01T00:00:00Z";

#[derive(Serialize)]
pub struct ModelList {
    object: &'static str,
    data: Vec<ModelCard>,
    has_more: bool,
    first_id: Option<String>,
    last_id: Option<String>,
}

#[derive(Serialize)]
struct ModelCard {
    id: String,
    object: &'static str,
    created: i64,
    owned_by: &'static str,
    kind: &'static str,
    #[serde(rename = "type")]
    card_type: &'static str,
    display_name: String,
    created_at: &'static str,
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
    let data: Vec<ModelCard> = served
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
            card_type: "model",
            display_name: model.id.as_str().to_owned(),
            created_at: LISTED_AT,
        })
        .collect();
    Ok(Json(ModelList {
        object: "list",
        has_more: false,
        first_id: data.first().map(|card| card.id.clone()),
        last_id: data.last().map(|card| card.id.clone()),
        data,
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

pub fn chat_route(gateway: Extension<Arc<Gateway>>) -> MethodRouter<PluginState> {
    post(chat_completions)
        .layer::<_, Infallible>(gateway)
        .layer::<_, Infallible>(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

async fn chat_completions(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    body: Result<Json<ChatCompletionBody>, JsonRejection>,
) -> Result<Response, OpenAiError> {
    let Json(body) = body.map_err(|rejection| unreadable(&rejection))?;
    let (question, shape) = request::question(body, Limits::of(&state)).await?;
    let answer =
        service::answer(&gateway, &state, &caller, credentials(&headers), question).await?;
    let queue_wait = HeaderValue::from(
        u64::try_from(answer.tokens.queue_wait().as_millis()).unwrap_or(u64::MAX),
    );
    let granted = HeaderValue::from(answer.granted.get());
    let mut response = if shape.stream {
        reply::streamed(answer, shape.usage_chunk)
    } else {
        reply::collected(answer).await?
    };
    response.headers_mut().insert(QUEUE_WAIT_HEADER, queue_wait);
    response.headers_mut().insert(GRANTED_HEADER, granted);
    Ok(response)
}

pub fn completion_route(gateway: Extension<Arc<Gateway>>) -> MethodRouter<PluginState> {
    post(completions)
        .layer::<_, Infallible>(gateway)
        .layer::<_, Infallible>(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

async fn completions(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    body: Result<Json<CompletionBody>, JsonRejection>,
) -> Result<Response, OpenAiError> {
    let Json(body) = body.map_err(|rejection| unreadable(&rejection))?;
    let (question, shape) = request::completion(body)?;
    let answer =
        service::answer(&gateway, &state, &caller, credentials(&headers), question).await?;
    let queue_wait = HeaderValue::from(
        u64::try_from(answer.tokens.queue_wait().as_millis()).unwrap_or(u64::MAX),
    );
    let granted = HeaderValue::from(answer.granted.get());
    let mut response = if shape.stream {
        reply::completion_streamed(answer, shape.usage_chunk)
    } else {
        reply::completion_collected(answer).await?
    };
    response.headers_mut().insert(QUEUE_WAIT_HEADER, queue_wait);
    response.headers_mut().insert(GRANTED_HEADER, granted);
    Ok(response)
}

pub(crate) fn unreadable(rejection: &JsonRejection) -> GatewayError {
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return GatewayError::InvalidRequest(format!(
            "The request body is larger than the {} MiB the gateway reads. Send a shorter conversation, fewer tools, or smaller images and files.",
            MAX_BODY_BYTES / (1024 * 1024)
        ));
    }
    GatewayError::InvalidRequest(rejection.body_text())
}

fn secret(headers: &HeaderMap) -> Option<&str> {
    let header = |name: &HeaderName| headers.get(name).and_then(|value| value.to_str().ok());
    header(&header::AUTHORIZATION)
        .and_then(|authorization| authorization.strip_prefix("Bearer "))
        .or_else(|| header(&API_KEY_HEADER))
        .map(str::trim)
        .filter(|secret| !secret.is_empty())
}

fn lab_token(headers: &HeaderMap) -> Option<&str> {
    credentials(headers).lab_token
}

pub(crate) fn credentials(headers: &HeaderMap) -> Credentials<'_> {
    let secret = secret(headers);
    Credentials {
        lab_token: secret.and_then(service::lab_token_of),
        access_key: secret.and_then(service::access_key_of),
    }
}
