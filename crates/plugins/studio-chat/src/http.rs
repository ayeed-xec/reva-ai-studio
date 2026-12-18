use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::{Extension, Json};
use futures::{Stream, StreamExt, stream};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use studio_ports::inference::{
    ChatMessage, ChatRequest, FinishReason, InferenceBackend, InferenceError, ModelId, ModelInfo,
    ModelKind, Role, StreamEvent, Thinking, Tier,
};
use studio_ports::metering::{ChatMeter, MeteredChat, MeteringError};
use uuid::Uuid;

use crate::USE_RESEARCH_MODELS;
use crate::attachments::{self, Blobs};
use crate::compaction::{self, COMPACT_AT, SUMMARY_TOKENS, Summary};
use crate::store;
use crate::teaching::{Batches, system_prompt};

const MAX_ANSWER_TOKENS: NonZeroU32 = NonZeroU32::MIN.saturating_add(4095);
const MAX_CONVERSATION_CHARS: usize = 400_000;
const SUMMARY_TIME_LIMIT: Duration = Duration::from_secs(120);
const NOT_REACHABLE: &str = "The model is not reachable right now. Try again in a minute.";
const NO_MODEL: &str = "No model is available right now. Try again in a minute.";
const STUDENT_TIER: &[Tier] = &[Tier::Student];
const BOTH_TIERS: &[Tier] = &[Tier::Student, Tier::Researcher];

pub(crate) type Inference = Arc<dyn InferenceBackend>;
pub(crate) type Meter = Arc<dyn ChatMeter<PluginState>>;

#[derive(Serialize)]
pub(crate) struct ModelList {
    models: Vec<Model>,
    embedding_models: Vec<Model>,
    tiers: Vec<TierState>,
}

#[derive(Serialize)]
struct TierState {
    tier: &'static str,
    running: bool,
}

fn tier_name(tier: Tier) -> &'static str {
    match tier {
        Tier::Student => "student",
        Tier::Researcher => "researcher",
    }
}

#[derive(Serialize)]
struct Model {
    id: String,
    tier: &'static str,
    vision: bool,
}

#[derive(Deserialize)]
pub(crate) struct Conversation {
    #[serde(default)]
    model: Option<String>,
    #[serde(default, rename = "conversation_id")]
    saved: Option<Uuid>,
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Message {
    role: Speaker,
    content: String,
    #[serde(default)]
    attachments: Vec<Uuid>,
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
    Extension(meter): Extension<Meter>,
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<ModelList>, Problem> {
    let (chat, embedding): (Vec<_>, Vec<_>) =
        offered(&inference, &meter, &state, reachable(&caller))
            .await?
            .into_iter()
            .partition(|(_, model)| model.kind == ModelKind::Chat);
    let cards = |models: Vec<(Tier, ModelInfo)>| {
        models
            .into_iter()
            .map(|(tier, model)| Model {
                id: model.id.as_str().to_owned(),
                vision: model.vision,
                tier: tier_name(tier),
            })
            .collect()
    };
    let mut tiers = Vec::new();
    for &tier in reachable(&caller) {
        tiers.push(TierState {
            tier: tier_name(tier),
            running: inference.models(tier).await.is_ok(),
        });
    }
    Ok(Json(ModelList {
        models: cards(chat),
        embedding_models: cards(embedding),
        tiers,
    }))
}

fn reachable(caller: &Caller) -> &'static [Tier] {
    if caller.holds(USE_RESEARCH_MODELS) {
        BOTH_TIERS
    } else {
        STUDENT_TIER
    }
}

async fn offered(
    inference: &Inference,
    meter: &Meter,
    state: &PluginState,
    tiers: &[Tier],
) -> Result<Vec<(Tier, ModelInfo)>, Problem> {
    let mut offered: Vec<(Tier, ModelInfo)> = Vec::new();
    for &tier in tiers {
        let listed = match inference.models(tier).await {
            Ok(listed) => listed,
            Err(_) if tier == Tier::Researcher => continue,
            Err(error) => return Err(refused(&error)),
        };
        for model in listed {
            if !offered.iter().any(|(_, seen)| seen.id == model.id)
                && meter
                    .available(state, &model.id)
                    .await
                    .map_err(|error| not_metered(&error))?
            {
                offered.push((tier, model));
            }
        }
    }
    Ok(offered)
}

pub(crate) async fn complete(
    Extension(inference): Extension<Inference>,
    Extension(meter): Extension<Meter>,
    Extension(roster): Extension<Batches>,
    Extension(blobs): Extension<Blobs>,
    State(state): State<PluginState>,
    caller: Caller,
    Json(conversation): Json<Conversation>,
) -> Result<Sse<impl Stream<Item = Result<Event, axum::Error>>>, Problem> {
    let (tier, model, vision, context) = chosen_model(
        &inference,
        &meter,
        &state,
        &caller,
        conversation.model.as_deref(),
    )
    .await?;
    let saved = conversation.saved;
    let attached = attached(&conversation)?;
    let mut request = chat_request(model, conversation)?;
    let mut characters = 0;
    for (index, ids) in attached {
        let message = &mut request.messages[index];
        for loaded in attachments::load(&state, &blobs, &caller, &ids, vision).await? {
            characters += loaded.text.chars().count();
            message.content.push_str("\n\n");
            message.content.push_str(&loaded.text);
            message.images.extend(loaded.images);
        }
    }
    if characters > attachments::MAX_ATTACHED_CHARS {
        return Err(Problem::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "attachments_too_long",
            format!(
                "The attached files hold {characters} characters of text; the limit is {}. Attach fewer files or start a new chat.",
                attachments::MAX_ATTACHED_CHARS
            ),
        ));
    }
    let prompt = system_prompt(&state, &roster, &caller).await?;
    let asking = Asking {
        meter: &meter,
        state: &state,
        user: caller.user().as_uuid(),
        tier,
        model: &request.model,
    };
    let (messages, summary) = fitted(&asking, context, saved, &prompt, &request.messages).await;
    request.messages = messages;
    let answer = meter
        .chat(
            &state,
            MeteredChat {
                user: caller.user().as_uuid(),
                tier,
                request,
            },
        )
        .await
        .map_err(|error| not_metered(&error))?;
    let compacted = summary.map(|summary| Event::default().event("compacted").json_data(summary));
    Ok(
        Sse::new(stream::iter(compacted).chain(answer.map(|event| sse_event(&event))))
            .keep_alive(KeepAlive::default()),
    )
}

struct Asking<'a> {
    meter: &'a Meter,
    state: &'a PluginState,
    user: Uuid,
    tier: Tier,
    model: &'a ModelId,
}

async fn fitted(
    asking: &Asking<'_>,
    context: Option<NonZeroU32>,
    saved: Option<Uuid>,
    prompt: &str,
    history: &[ChatMessage],
) -> (Vec<ChatMessage>, Option<Summary>) {
    let pool = asking.state.db.pool();
    let setting = asking.state.policy().number(&COMPACT_AT);
    let limit = compaction::limit(setting, context, MAX_ANSWER_TOKENS);
    let found = match saved {
        Some(id) => store::summary(pool, asking.user, id)
            .await
            .inspect_err(|error| tracing::warn!(%error, "the chat summary could not be read"))
            .ok()
            .flatten(),
        None => None,
    };
    let stored = found.as_ref().and_then(|row| {
        Some(Summary {
            turns: u32::try_from(row.summary_turns?).ok()?,
            text: row.summary.clone()?,
        })
    });
    let step = compaction::plan(prompt, history, stored.as_ref(), limit, found.is_some());
    let (messages, summary) =
        compaction::compacted(step, |messages| summarize(asking, messages)).await;
    if let (Some(summary), Some(id)) = (&summary, saved) {
        let turns = i32::try_from(summary.turns).unwrap_or(i32::MAX);
        let kept = store::save_summary(
            pool,
            asking.user,
            id,
            turns,
            &summary.text,
            asking.state.clock.now(),
        )
        .await;
        if let Err(error) = kept {
            tracing::warn!(%error, "the chat summary could not be saved; it is used for this answer only");
        }
    }
    (messages, summary)
}

async fn summarize(asking: &Asking<'_>, messages: Vec<ChatMessage>) -> Result<String, String> {
    let request = ChatRequest {
        model: asking.model.clone(),
        messages,
        max_tokens: SUMMARY_TOKENS,
        thinking: Thinking::Off,
        user: None,
    };
    let written = tokio::time::timeout(SUMMARY_TIME_LIMIT, async {
        let mut tokens = asking
            .meter
            .chat(
                asking.state,
                MeteredChat {
                    user: asking.user,
                    tier: asking.tier,
                    request,
                },
            )
            .await
            .map_err(|error| error.to_string())?;
        let mut text = String::new();
        while let Some(event) = tokens.next().await {
            match event.map_err(|error| error.to_string())? {
                StreamEvent::Token(piece) => text.push_str(&piece),
                StreamEvent::Finished(_) => return Ok(text),
            }
        }
        Err("the summary stopped before it was finished".to_owned())
    })
    .await;
    written.unwrap_or_else(|_| Err("the summary took longer than its time limit".to_owned()))
}

fn attached(conversation: &Conversation) -> Result<Vec<(usize, Vec<Uuid>)>, Problem> {
    let attached: Vec<(usize, Vec<Uuid>)> = conversation
        .messages
        .iter()
        .enumerate()
        .filter(|(_, message)| message.role == Speaker::User && !message.attachments.is_empty())
        .map(|(index, message)| (index, message.attachments.clone()))
        .collect();
    let total: usize = attached.iter().map(|(_, ids)| ids.len()).sum();
    if attached
        .iter()
        .any(|(_, ids)| ids.len() > attachments::MAX_PER_MESSAGE)
        || total > attachments::MAX_PER_CONVERSATION
    {
        return Err(Problem::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_many_attachments",
            format!(
                "Attach at most {} files to a message and {} to a chat.",
                attachments::MAX_PER_MESSAGE,
                attachments::MAX_PER_CONVERSATION
            ),
        ));
    }
    Ok(attached)
}

pub(crate) async fn chosen_model(
    inference: &Inference,
    meter: &Meter,
    state: &PluginState,
    caller: &Caller,
    named: Option<&str>,
) -> Result<(Tier, ModelId, bool, Option<NonZeroU32>), Problem> {
    let mut chat = offered(inference, meter, state, reachable(caller))
        .await?
        .into_iter()
        .filter(|(_, model)| model.kind == ModelKind::Chat);
    let Some(name) = named else {
        return chat
            .next()
            .map(|(tier, model)| (tier, model.id, model.vision, model.context_tokens))
            .ok_or_else(|| {
                Problem::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "inference_unavailable",
                    NO_MODEL,
                )
            });
    };
    let id = ModelId::new(name).map_err(|error| {
        Problem::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_model",
            error.to_string(),
        )
    })?;
    if let Some((tier, model)) = chat.find(|(_, model)| model.id == id) {
        return Ok((tier, id, model.vision, model.context_tokens));
    }
    let research_only = !caller.holds(USE_RESEARCH_MODELS)
        && inference
            .models(Tier::Researcher)
            .await
            .is_ok_and(|listed| listed.iter().any(|model| model.id == id));
    if research_only {
        return Err(Problem::new(
            StatusCode::FORBIDDEN,
            "research_model",
            "This model is for researchers. Choose a class model from the list.",
        ));
    }
    Ok((Tier::Student, id, false, None))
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
                images: Vec::new(),
            })
            .collect(),
        max_tokens: MAX_ANSWER_TOKENS,
        thinking: Thinking::Off,
        user: None,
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

pub(crate) fn refused(error: &InferenceError) -> Problem {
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

pub(crate) fn not_metered(error: &MeteringError) -> Problem {
    match error {
        MeteringError::OverBudget { message, .. } => Problem::new(
            StatusCode::TOO_MANY_REQUESTS,
            "budget_exhausted",
            message.clone(),
        ),
        MeteringError::PromptTooLong(message) => Problem::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "prompt_too_long",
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
