use std::num::NonZeroU32;
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::{Extension, Json};
use futures::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use studio_ports::inference::{
    ChatMessage, ChatRequest, FinishReason, InferenceBackend, InferenceError, ModelId, ModelInfo,
    ModelKind, Role, StreamEvent, Tier,
};
use studio_ports::metering::{ChatMeter, MeteredChat, MeteringError};

const MAX_ANSWER_TOKENS: NonZeroU32 = NonZeroU32::MIN.saturating_add(1023);
const MAX_CONVERSATION_CHARS: usize = 32_000;
const NOT_REACHABLE: &str = "The model is not reachable right now. Try again in a minute.";
const NO_MODEL: &str = "No model is available right now. Try again in a minute.";

type Inference = Arc<dyn InferenceBackend>;
type Meter = Arc<dyn ChatMeter<PluginState>>;

#[derive(Serialize)]
pub(crate) struct ModelList {
    models: Vec<Model>,
    embedding_models: Vec<Model>,
}

#[derive(Serialize)]
struct Model {
    id: String,
}

#[derive(Deserialize)]
pub(crate) struct Conversation {
    #[serde(default)]
    model: Option<String>,
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Message {
    role: Speaker,
    content: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Speaker {
    User,
    Assistant,
}

#[derive(Serialize)]
struct Token<'a> {
    text: &'a str,
}

#[derive(Serialize)]
struct Done {
    reason: &'static str,
    prompt_tokens: u32,
    completion_tokens: u32,
}

#[derive(Serialize)]
struct Failure {
    message: String,
}

pub(crate) async fn models(
    Extension(inference): Extension<Inference>,
) -> Result<Json<ModelList>, Problem> {
    let models = inference
        .models(Tier::Student)
        .await
        .map_err(|error| refused(&error))?;
    let (chat, embedding): (Vec<_>, Vec<_>) = models
        .into_iter()
        .partition(|model| model.kind == ModelKind::Chat);
    let cards = |models: Vec<ModelInfo>| {
        models
            .into_iter()
            .map(|model| Model {
                id: model.id.as_str().to_owned(),
            })
            .collect()
    };
    Ok(Json(ModelList {
        models: cards(chat),
        embedding_models: cards(embedding),
    }))
}

pub(crate) async fn complete(
    Extension(inference): Extension<Inference>,
    Extension(meter): Extension<Meter>,
    State(state): State<PluginState>,
    caller: Caller,
    Json(conversation): Json<Conversation>,
) -> Result<Sse<impl Stream<Item = Result<Event, axum::Error>>>, Problem> {
    let model = chosen_model(&inference, conversation.model.as_deref()).await?;
    let request = chat_request(model, conversation)?;
    let answer = meter
        .chat(
            &state,
            MeteredChat {
                user: caller.user().as_uuid(),
                tier: Tier::Student,
                request,
            },
        )
        .await
        .map_err(|error| not_metered(&error))?;
    Ok(Sse::new(answer.map(|event| sse_event(&event))).keep_alive(KeepAlive::default()))
}

async fn chosen_model(inference: &Inference, named: Option<&str>) -> Result<ModelId, Problem> {
    if let Some(name) = named {
        return ModelId::new(name).map_err(|error| {
            Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_model",
                error.to_string(),
            )
        });
    }
    let listed = inference
        .models(Tier::Student)
        .await
        .map_err(|error| refused(&error))?;
    listed
        .into_iter()
        .find(|model| model.kind == ModelKind::Chat)
        .map(|model| model.id)
        .ok_or_else(|| {
            Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "inference_unavailable",
                NO_MODEL,
            )
        })
}

fn chat_request(model: ModelId, conversation: Conversation) -> Result<ChatRequest, Problem> {
    if conversation.messages.last().map(|message| message.role) != Some(Speaker::User) {
        return Err(Problem::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "no_question",
            "The conversation must end with your message. Type a message and send it again.",
        ));
    }
    let length: usize = conversation
        .messages
        .iter()
        .map(|message| message.content.chars().count())
        .sum();
    if length > MAX_CONVERSATION_CHARS {
        return Err(Problem::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "conversation_too_long",
            format!(
                "The conversation is {length} characters long; the limit is {MAX_CONVERSATION_CHARS}. Start a new chat to continue."
            ),
        ));
    }
    Ok(ChatRequest {
        model,
        messages: conversation
            .messages
            .into_iter()
            .map(|message| ChatMessage {
                role: match message.role {
                    Speaker::User => Role::User,
                    Speaker::Assistant => Role::Assistant,
                },
                content: message.content,
            })
            .collect(),
        max_tokens: MAX_ANSWER_TOKENS,
    })
}

fn sse_event(event: &Result<StreamEvent, InferenceError>) -> Result<Event, axum::Error> {
    match event {
        Ok(StreamEvent::Token(text)) => Event::default().event("token").json_data(Token { text }),
        Ok(StreamEvent::Finished(finish)) => Event::default().event("done").json_data(Done {
            reason: match finish.reason {
                FinishReason::Stop => "stop",
                FinishReason::Length => "length",
            },
            prompt_tokens: finish.usage.prompt_tokens,
            completion_tokens: finish.usage.completion_tokens,
        }),
        Err(error) => Event::default().event("error").json_data(Failure {
            message: plain(error),
        }),
    }
}

fn refused(error: &InferenceError) -> Problem {
    let (status, code) = match error {
        InferenceError::Unavailable(_) => {
            (StatusCode::SERVICE_UNAVAILABLE, "inference_unavailable")
        }
        InferenceError::ModelNotFound(_) => (StatusCode::UNPROCESSABLE_ENTITY, "unknown_model"),
        InferenceError::Rejected(_) => (StatusCode::UNPROCESSABLE_ENTITY, "request_rejected"),
        InferenceError::Interrupted(_) => (StatusCode::BAD_GATEWAY, "answer_interrupted"),
    };
    Problem::new(status, code, plain(error))
}

fn not_metered(error: &MeteringError) -> Problem {
    match error {
        MeteringError::OverBudget { message, .. } => Problem::new(
            StatusCode::TOO_MANY_REQUESTS,
            "budget_exhausted",
            message.clone(),
        ),
        MeteringError::Unavailable(_) => Problem::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "usage_unavailable",
            "Your token budget could not be checked right now. Try again in a minute.",
        ),
        MeteringError::Inference(error) => refused(error),
    }
}

fn plain(error: &InferenceError) -> String {
    match error {
        InferenceError::Unavailable(_) => NOT_REACHABLE.to_owned(),
        other => other.to_string(),
    }
}
