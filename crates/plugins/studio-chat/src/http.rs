use std::num::NonZeroU32;
use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::{Extension, Json};
use futures::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use studio_plugin::Problem;
use studio_ports::inference::{
    ChatMessage, ChatRequest, FinishReason, InferenceBackend, InferenceError, ModelId, ModelKind,
    Role, StreamEvent, Tier,
};

const MAX_ANSWER_TOKENS: NonZeroU32 = NonZeroU32::MIN.saturating_add(1023);
const MAX_CONVERSATION_CHARS: usize = 32_000;

type Inference = Arc<dyn InferenceBackend>;

#[derive(Serialize)]
pub(crate) struct ModelList {
    models: Vec<Model>,
}

#[derive(Serialize)]
struct Model {
    id: String,
}

#[derive(Deserialize)]
pub(crate) struct Conversation {
    model: String,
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
    Ok(Json(ModelList {
        models: models
            .into_iter()
            .filter(|model| model.kind == ModelKind::Chat)
            .map(|model| Model {
                id: model.id.as_str().to_owned(),
            })
            .collect(),
    }))
}

pub(crate) async fn complete(
    Extension(inference): Extension<Inference>,
    Json(conversation): Json<Conversation>,
) -> Result<Sse<impl Stream<Item = Result<Event, axum::Error>>>, Problem> {
    let request = chat_request(conversation)?;
    let answer = inference
        .chat(Tier::Student, request)
        .await
        .map_err(|error| refused(&error))?;
    Ok(Sse::new(answer.map(|event| sse_event(&event))).keep_alive(KeepAlive::default()))
}

fn chat_request(conversation: Conversation) -> Result<ChatRequest, Problem> {
    let model = ModelId::new(conversation.model).map_err(|error| {
        Problem::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_model",
            error.to_string(),
        )
    })?;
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
            message: error.to_string(),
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
    Problem::new(status, code, error.to_string())
}
