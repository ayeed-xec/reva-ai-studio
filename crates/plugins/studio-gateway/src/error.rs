use std::num::NonZeroU32;
use std::time::Duration;

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use studio_plugin::Problem;
use studio_ports::inference::{InferenceError, ModelId, ToolChatError};
use studio_ports::lab_hours::LabHoursError;
use studio_ports::labs::LabAccessError;
use time::OffsetDateTime;

use crate::domain::{
    EmbeddingInputRefused, InvalidKeyName, InvalidLabId, InvalidSettings, PromptOverCap,
    PromptRefused,
};
use crate::scheduler::Refusal;

#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    #[error("the gateway tables could not be used: {0}")]
    Store(#[from] sqlx::Error),
    #[error("column {column} holds a value outside the range the gateway accepts")]
    StoredValueOutOfRange { column: &'static str },
    #[error("an access key could not be generated: {0}")]
    Randomness(#[from] getrandom::Error),
    #[error(transparent)]
    Inference(#[from] InferenceError),
    #[error("{0}")]
    InvalidRequest(String),
    #[error(transparent)]
    InvalidLab(#[from] InvalidLabId),
    #[error(transparent)]
    InvalidKeyName(#[from] InvalidKeyName),
    #[error("{0}")]
    InvalidKeyLifetime(String),
    #[error(
        "You already have {limit} access keys, the most allowed. Revoke one you no longer use, then create the new one."
    )]
    TooManyAccessKeys { limit: u32 },
    #[error("the audit log could not be written: {0}")]
    Audit(#[from] studio_db::DbError),
    #[error(
        "This access key is not valid: it has expired, was revoked, or belongs to someone else. Open your lab again, or make a new key under Access keys."
    )]
    InvalidLabToken,
    #[error(
        "This lab is not open to you. Open it from your lab list; if it is not there, ask your faculty to publish it to your batch."
    )]
    LabNotOpen,
    #[error(transparent)]
    Labs(#[from] LabAccessError),
    #[error(
        "Your message is about {estimated} tokens, more than the {cap} this lab accepts even after leaving out earlier turns. Shorten it and send it again."
    )]
    PromptOverCap { estimated: u32, cap: NonZeroU32 },
    #[error(
        "Your message is about {estimated} tokens, too long for the {context} tokens the model reads at once with room left for an answer, even after leaving out earlier turns. Shorten it and send it again."
    )]
    PromptOverContext { estimated: u32, context: NonZeroU32 },
    #[error(
        "This request is about {estimated} tokens, of which about {tools} describe its tools, more than the {cap} prompt tokens allowed here even after leaving out earlier turns. Send fewer or shorter tool definitions, or ask an administrator to raise the prompt cap."
    )]
    PromptOverCapWithTools {
        estimated: u32,
        cap: NonZeroU32,
        tools: u32,
    },
    #[error(
        "Tool calling is not enabled on the model server for {0}. An administrator turns it on for the engine that serves it (Cluster console, Serving, Tool calling), which starts vLLM with --enable-auto-tool-choice and --tool-call-parser (the parser depends on the model). Until then, send the request without tools."
    )]
    ToolsNotEnabled(ModelId),
    #[error(
        "Coding tools need a personal access key and are not available on lab tokens. Make a key under AI, Access keys and give it to your coding tool, or send this request without tools and tool messages."
    )]
    ToolsNotAllowedInLab,
    #[error(
        "Images and files need a personal access key and are not available on lab tokens. Make a key under AI, Access keys, or send this request as text only."
    )]
    AttachmentsNotAllowedInLab,
    #[error(
        "You already have the most requests allowed at once waiting or running ({limit}). Wait for an answer to finish, then send the next one; try again in {} seconds.", retry_seconds(*retry_after)
    )]
    InFlight { limit: u32, retry_after: Duration },
    #[error(
        "The queue is full: you would be number {position} in it, and it holds no more requests for now. Try again in {} seconds.", retry_seconds(*retry_after)
    )]
    QueueFull {
        position: usize,
        retry_after: Duration,
    },
    #[error(
        "Your request waited {} seconds in the queue, the longest the gateway lets a request wait, and was still number {position} in it. Try again in {} seconds.", waited.as_secs(), retry_seconds(*retry_after)
    )]
    QueueTimeout {
        waited: Duration,
        position: usize,
        retry_after: Duration,
    },
    #[error(
        "The model service did not start answering within {} seconds. Try again shortly; if it keeps happening, tell the platform administrator.", .0.as_secs()
    )]
    UpstreamTimeout(Duration),
    #[error(transparent)]
    InvalidSettings(#[from] InvalidSettings),
    #[error("{0}")]
    NotFound(String),
    #[error(
        "An administrator has turned off {0} for now. Choose another model from the model list."
    )]
    ModelOff(ModelId),
    #[error(
        "{0} is a chat model, so it cannot make embeddings. Use a model marked Embeddings in the model list."
    )]
    NotAnEmbeddingModel(ModelId),
    #[error(transparent)]
    EmbeddingInput(#[from] EmbeddingInputRefused),
    #[error("{message}")]
    OverBudget {
        message: String,
        retry_after: Duration,
    },
    #[error("{0}")]
    Forbidden(String),
    #[error(
        "This access key has sent {limit} requests in the last minute, the most each key may send. Try again in {} seconds.", retry_seconds(*retry_after)
    )]
    KeyRateLimited { limit: u32, retry_after: Duration },
    #[error("{message}")]
    KeyBudgetSpent {
        message: String,
        retry_after: Duration,
    },
    #[error(
        "Your access keys are paused while your lab \"{lab}\" is running, because it allows only hints or no AI help. Use the AI help inside the lab instead. Your keys work again when the lab ends at {}.", india_time(*until)
    )]
    KeyPausedInLab { lab: String, until: OffsetDateTime },
    #[error(transparent)]
    LabHours(#[from] LabHoursError),
}

impl From<PromptOverCap> for GatewayError {
    fn from(over: PromptOverCap) -> Self {
        Self::PromptOverCap {
            estimated: over.estimated,
            cap: over.cap,
        }
    }
}

impl From<PromptRefused> for GatewayError {
    fn from(refused: PromptRefused) -> Self {
        match refused {
            PromptRefused::OverCap(over) => over.into(),
            PromptRefused::OverContext(over) => Self::PromptOverContext {
                estimated: over.estimated,
                context: over.context,
            },
        }
    }
}

impl From<ToolChatError> for GatewayError {
    fn from(error: ToolChatError) -> Self {
        match error {
            ToolChatError::NotEnabled { model, detail } => {
                tracing::warn!(%model, %detail, "the model server refused a request that offers tools");
                Self::ToolsNotEnabled(model)
            }
            ToolChatError::Inference(error) => Self::Inference(error),
        }
    }
}

impl From<Refusal> for GatewayError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::InFlight { limit, retry_after } => Self::InFlight { limit, retry_after },
            Refusal::QueueFull {
                position,
                retry_after,
            } => Self::QueueFull {
                position,
                retry_after,
            },
            Refusal::WaitedTooLong {
                waited,
                position,
                retry_after,
            } => Self::QueueTimeout {
                waited,
                position,
                retry_after,
            },
        }
    }
}

impl GatewayError {
    fn status_and_code(&self) -> (StatusCode, &'static str) {
        match self {
            Self::Store(_) | Self::StoredValueOutOfRange { .. } | Self::Audit(_) => {
                (StatusCode::SERVICE_UNAVAILABLE, "gateway_store_unavailable")
            }
            Self::Randomness(_) => (StatusCode::SERVICE_UNAVAILABLE, "token_unavailable"),
            Self::Inference(InferenceError::Unavailable(_)) => {
                (StatusCode::SERVICE_UNAVAILABLE, "inference_unavailable")
            }
            Self::Inference(InferenceError::ModelNotFound(_)) => {
                (StatusCode::NOT_FOUND, "model_not_found")
            }
            Self::Inference(InferenceError::Rejected(_)) => {
                (StatusCode::BAD_REQUEST, "request_rejected")
            }
            Self::Inference(InferenceError::Interrupted(_)) => {
                (StatusCode::BAD_GATEWAY, "answer_interrupted")
            }
            Self::EmbeddingInput(EmbeddingInputRefused::TooMany(_)) => {
                (StatusCode::PAYLOAD_TOO_LARGE, "too_many_inputs")
            }
            Self::EmbeddingInput(EmbeddingInputRefused::TooLong { .. }) => {
                (StatusCode::PAYLOAD_TOO_LARGE, "input_too_long")
            }
            Self::InvalidRequest(_) | Self::EmbeddingInput(_) => {
                (StatusCode::BAD_REQUEST, "invalid_request")
            }
            Self::InvalidLab(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_lab"),
            Self::InvalidKeyName(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_key_name"),
            Self::InvalidKeyLifetime(_) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "invalid_key_lifetime")
            }
            Self::TooManyAccessKeys { .. } => (StatusCode::CONFLICT, "too_many_access_keys"),
            Self::InvalidLabToken => (StatusCode::UNAUTHORIZED, "invalid_lab_token"),
            Self::LabNotOpen => (StatusCode::FORBIDDEN, "lab_not_open"),
            Self::Labs(_) | Self::LabHours(_) => {
                (StatusCode::SERVICE_UNAVAILABLE, "labs_unavailable")
            }
            Self::PromptOverCap { .. }
            | Self::PromptOverContext { .. }
            | Self::PromptOverCapWithTools { .. } => (StatusCode::BAD_REQUEST, "prompt_over_cap"),
            Self::ToolsNotEnabled(_) => (StatusCode::BAD_REQUEST, "tool_calling_not_enabled"),
            Self::ToolsNotAllowedInLab => (StatusCode::FORBIDDEN, "tools_not_allowed_in_lab"),
            Self::AttachmentsNotAllowedInLab => {
                (StatusCode::FORBIDDEN, "attachments_not_allowed_in_lab")
            }
            Self::InFlight { .. } => (StatusCode::TOO_MANY_REQUESTS, "request_in_flight"),
            Self::QueueFull { .. } => (StatusCode::TOO_MANY_REQUESTS, "queue_full"),
            Self::QueueTimeout { .. } => (StatusCode::TOO_MANY_REQUESTS, "queue_timeout"),
            Self::UpstreamTimeout(_) => (StatusCode::GATEWAY_TIMEOUT, "upstream_timeout"),
            Self::InvalidSettings(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_settings"),
            Self::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            Self::ModelOff(_) => (StatusCode::FORBIDDEN, "model_turned_off"),
            Self::NotAnEmbeddingModel(_) => (StatusCode::BAD_REQUEST, "not_an_embedding_model"),
            Self::OverBudget { .. } => (StatusCode::TOO_MANY_REQUESTS, "budget_exhausted"),
            Self::Forbidden(_) => (StatusCode::FORBIDDEN, "not_yours_to_see"),
            Self::KeyRateLimited { .. } => (StatusCode::TOO_MANY_REQUESTS, "key_rate_limited"),
            Self::KeyBudgetSpent { .. } => (StatusCode::TOO_MANY_REQUESTS, "key_budget_exhausted"),
            Self::KeyPausedInLab { .. } => (StatusCode::FORBIDDEN, "key_paused_in_lab"),
        }
    }

    fn message(&self) -> String {
        match self {
            Self::Store(_) | Self::StoredValueOutOfRange { .. } | Self::Audit(_) => {
                tracing::error!(error = %self, "the gateway could not use its tables");
                "The gateway could not reach its database. Try again in a minute; if it keeps failing, tell the platform administrator.".to_owned()
            }
            Self::Randomness(_) => {
                tracing::error!(error = %self, "an access key could not be generated");
                "Your access key could not be created. Try again; if it keeps failing, tell the platform administrator.".to_owned()
            }
            Self::Labs(_) | Self::LabHours(_) => {
                tracing::error!(error = %self, "the labs could not be read");
                "Your labs could not be checked right now. Try again in a minute.".to_owned()
            }
            Self::Inference(InferenceError::Unavailable(_)) => {
                tracing::error!(error = %self, "the model service could not be reached");
                "The model is not reachable right now. Try again in a minute.".to_owned()
            }
            _ => self.to_string(),
        }
    }

    fn retry_after(&self) -> Option<u64> {
        match self {
            Self::InFlight { retry_after, .. }
            | Self::QueueFull { retry_after, .. }
            | Self::QueueTimeout { retry_after, .. }
            | Self::OverBudget { retry_after, .. }
            | Self::KeyRateLimited { retry_after, .. }
            | Self::KeyBudgetSpent { retry_after, .. } => Some(retry_seconds(*retry_after)),
            _ => None,
        }
    }

    fn position(&self) -> Option<usize> {
        match self {
            Self::QueueFull { position, .. } | Self::QueueTimeout { position, .. } => {
                Some(*position)
            }
            _ => None,
        }
    }
}

fn india_time(at: OffsetDateTime) -> String {
    let local = at.to_offset(crate::budget::IST);
    format!("{:02}:{:02} India time", local.hour(), local.minute())
}

fn retry_seconds(wait: Duration) -> u64 {
    wait.as_secs().saturating_add(1)
}

impl From<GatewayError> for Problem {
    fn from(error: GatewayError) -> Self {
        let (status, code) = error.status_and_code();
        Problem::new(status, code, error.message())
    }
}

pub struct OpenAiError(GatewayError);

impl<E: Into<GatewayError>> From<E> for OpenAiError {
    fn from(error: E) -> Self {
        Self(error.into())
    }
}

#[derive(Serialize)]
struct OpenAiBody {
    error: OpenAiDetail,
}

#[derive(Serialize)]
pub struct OpenAiDetail {
    pub message: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<usize>,
}

impl OpenAiError {
    pub fn detail(&self) -> OpenAiDetail {
        let (status, code) = self.0.status_and_code();
        OpenAiDetail {
            message: self.0.message(),
            kind: error_kind(status),
            code,
            position: self.0.position(),
        }
    }
}

fn error_kind(status: StatusCode) -> &'static str {
    match status {
        StatusCode::UNAUTHORIZED => "authentication_error",
        StatusCode::TOO_MANY_REQUESTS => "rate_limit_error",
        status if status.is_client_error() => "invalid_request_error",
        _ => "server_error",
    }
}

impl IntoResponse for OpenAiError {
    fn into_response(self) -> Response {
        let (status, _) = self.0.status_and_code();
        let retry_after = self.0.retry_after();
        let mut response = (
            status,
            Json(OpenAiBody {
                error: self.detail(),
            }),
        )
            .into_response();
        if let Some(seconds) = retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

pub struct AnthropicError(GatewayError);

impl<E: Into<GatewayError>> From<E> for AnthropicError {
    fn from(error: E) -> Self {
        Self(error.into())
    }
}

#[derive(Serialize)]
pub struct AnthropicBody {
    #[serde(rename = "type")]
    kind: &'static str,
    error: AnthropicDetail,
}

#[derive(Serialize)]
struct AnthropicDetail {
    #[serde(rename = "type")]
    kind: &'static str,
    message: String,
}

impl AnthropicError {
    pub fn body(&self) -> AnthropicBody {
        let (status, _) = self.0.status_and_code();
        AnthropicBody {
            kind: "error",
            error: AnthropicDetail {
                kind: anthropic_kind(status),
                message: self.0.message(),
            },
        }
    }
}

pub fn anthropic_kind(status: StatusCode) -> &'static str {
    match status {
        StatusCode::UNAUTHORIZED => "authentication_error",
        StatusCode::FORBIDDEN => "permission_error",
        StatusCode::NOT_FOUND => "not_found_error",
        StatusCode::PAYLOAD_TOO_LARGE => "request_too_large",
        StatusCode::TOO_MANY_REQUESTS => "rate_limit_error",
        StatusCode::SERVICE_UNAVAILABLE => "overloaded_error",
        status if status.is_client_error() => "invalid_request_error",
        _ => "api_error",
    }
}

impl IntoResponse for AnthropicError {
    fn into_response(self) -> Response {
        let (status, _) = self.0.status_and_code();
        let retry_after = self.0.retry_after();
        let mut response = (status, Json(self.body())).into_response();
        if let Some(seconds) = retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}
