//! The contract of [`InferenceBackend`].

use std::num::NonZeroU32;

use futures::{StreamExt, TryStreamExt};

use super::{Checked, ContractViolation, ensure, expect_failure};
use crate::inference::{
    ChatMessage, ChatRequest, CompletionRequest, EmbeddingRequest, Finish, InferenceBackend,
    InferenceError, ModelId, ModelKind, Role, Sampling, StreamEvent, Thinking, Tier, TokenStream,
    ToolChatMessage, ToolChatRequest, ToolStreamEvent,
};

const SHORT_ANSWER: NonZeroU32 = NonZeroU32::MIN.saturating_add(31);
const LONG_ANSWER: NonZeroU32 = NonZeroU32::MIN.saturating_add(255);

/// The models the inference suite uses on one tier.
///
/// ```
/// use studio_ports::contract::inference::InferenceFixture;
/// use studio_ports::inference::{ModelId, Tier};
///
/// let fixture = InferenceFixture {
///     tier: Tier::Student,
///     chat_model: ModelId::new("student-chat")?,
///     embedding_model: ModelId::new("student-embed")?,
///     missing_model: ModelId::new("not-served")?,
/// };
/// # drop(fixture);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone)]
pub struct InferenceFixture {
    /// The tier every request goes to.
    pub tier: Tier,
    /// A chat model served on the tier.
    pub chat_model: ModelId,
    /// An embedding model served on the tier.
    pub embedding_model: ModelId,
    /// A model the tier does not serve.
    pub missing_model: ModelId,
}

/// Runs every inference check against `backend`.
///
/// ```
/// use studio_ports::contract::inference::{run, InferenceFixture};
/// use studio_ports::fakes::ScriptedInference;
/// use studio_ports::inference::{ModelId, Tier};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let fixture = InferenceFixture {
///     tier: Tier::Researcher,
///     chat_model: ModelId::new("researcher-chat")?,
///     embedding_model: ModelId::new("researcher-embed")?,
///     missing_model: ModelId::new("not-served")?,
/// };
/// let backend = ScriptedInference::new()
///     .with_chat_model(fixture.tier, fixture.chat_model.clone())
///     .with_embedding_model(fixture.tier, fixture.embedding_model.clone());
/// run(&backend, &fixture).await?;
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns the first check the backend fails.
pub async fn run(
    backend: &dyn InferenceBackend,
    fixture: &InferenceFixture,
) -> Result<(), ContractViolation> {
    model_list_names_fixture_models(backend, fixture).await?;
    chat_streams_tokens_then_one_finish(backend, fixture).await?;
    chat_that_may_use_tools_ends_with_one_finish(backend, fixture).await?;
    completion_respects_max_tokens(backend, fixture).await?;
    embeddings_match_inputs(backend, fixture).await?;
    unknown_model_is_reported(backend, fixture).await?;
    dropped_stream_leaves_backend_usable(backend, fixture).await
}

async fn model_list_names_fixture_models(
    backend: &dyn InferenceBackend,
    fixture: &InferenceFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "model_list_names_fixture_models";
    let models = backend.models(fixture.tier).await.during(CHECK)?;
    let lists = |id: &ModelId, kind| {
        models
            .iter()
            .any(|model| model.id == *id && model.kind == kind)
    };
    ensure(lists(&fixture.chat_model, ModelKind::Chat), CHECK, || {
        format!("chat model `{}` is not listed", fixture.chat_model)
    })?;
    ensure(
        lists(&fixture.embedding_model, ModelKind::Embedding),
        CHECK,
        || {
            format!(
                "embedding model `{}` is not listed",
                fixture.embedding_model
            )
        },
    )
}

async fn chat_streams_tokens_then_one_finish(
    backend: &dyn InferenceBackend,
    fixture: &InferenceFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "chat_streams_tokens_then_one_finish";
    let stream = backend
        .chat(
            fixture.tier,
            chat_request(&fixture.chat_model, SHORT_ANSWER),
        )
        .await
        .during(CHECK)?;
    let events = collect(stream, CHECK).await?;
    let finishes = events
        .iter()
        .filter(|event| matches!(event, StreamEvent::Finished(_)))
        .count();
    ensure(finishes == 1, CHECK, || {
        format!("the stream ended {finishes} times")
    })?;
    ensure(
        matches!(events.last(), Some(StreamEvent::Finished(_))),
        CHECK,
        || "the finish was not the last event".to_owned(),
    )?;
    ensure(
        events
            .iter()
            .any(|event| matches!(event, StreamEvent::Token(_))),
        CHECK,
        || "the stream carried no tokens".to_owned(),
    )
}

async fn chat_that_may_use_tools_ends_with_one_finish(
    backend: &dyn InferenceBackend,
    fixture: &InferenceFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "chat_that_may_use_tools_ends_with_one_finish";
    let plain = chat_request(&fixture.chat_model, SHORT_ANSWER);
    let request = ToolChatRequest {
        model: plain.model,
        messages: plain
            .messages
            .into_iter()
            .map(ToolChatMessage::Text)
            .collect(),
        max_tokens: plain.max_tokens,
        thinking: plain.thinking,
        tools: Vec::new(),
        tool_choice: None,
        parallel_tool_calls: None,
        sampling: Sampling::default(),
        user: None,
    };
    let stream = backend
        .chat_with_tools(fixture.tier, request)
        .await
        .during(CHECK)?;
    let events: Vec<ToolStreamEvent> = stream.try_collect().await.during(CHECK)?;
    let finishes = events
        .iter()
        .filter(|event| matches!(event, ToolStreamEvent::Finished(_)))
        .count();
    ensure(finishes == 1, CHECK, || {
        format!("the stream ended {finishes} times")
    })?;
    ensure(
        matches!(events.last(), Some(ToolStreamEvent::Finished(_))),
        CHECK,
        || "the finish was not the last event".to_owned(),
    )?;
    ensure(
        events
            .iter()
            .any(|event| matches!(event, ToolStreamEvent::Token(_))),
        CHECK,
        || "a request that offers no tools was not answered in text".to_owned(),
    )
}

async fn completion_respects_max_tokens(
    backend: &dyn InferenceBackend,
    fixture: &InferenceFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "completion_respects_max_tokens";
    let request = CompletionRequest {
        model: fixture.chat_model.clone(),
        prompt: "Count from one to twenty:".to_owned(),
        max_tokens: NonZeroU32::MIN,
        sampling: Sampling::default(),
        user: None,
    };
    let stream = backend
        .complete(fixture.tier, request)
        .await
        .during(CHECK)?;
    let finish = finish_of(&collect(stream, CHECK).await?, CHECK)?;
    ensure(finish.usage.completion_tokens <= 1, CHECK, || {
        format!(
            "max_tokens was 1 but the answer used {}",
            finish.usage.completion_tokens
        )
    })
}

async fn embeddings_match_inputs(
    backend: &dyn InferenceBackend,
    fixture: &InferenceFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "embeddings_match_inputs";
    let request = EmbeddingRequest {
        model: fixture.embedding_model.clone(),
        inputs: vec![
            "GPUs run many threads at once.".to_owned(),
            "A notebook keeps code and results together.".to_owned(),
        ],
        user: None,
    };
    let embeddings = backend
        .embed(fixture.tier, request)
        .await
        .during(CHECK)?
        .vectors;
    ensure(embeddings.len() == 2, CHECK, || {
        format!("2 inputs gave {} embeddings", embeddings.len())
    })?;
    let dimensions: Vec<usize> = embeddings
        .iter()
        .map(|embedding| embedding.values.len())
        .collect();
    ensure(
        dimensions
            .iter()
            .all(|size| *size > 0 && Some(size) == dimensions.first()),
        CHECK,
        || format!("embedding sizes differ or are empty: {dimensions:?}"),
    )
}

async fn unknown_model_is_reported(
    backend: &dyn InferenceBackend,
    fixture: &InferenceFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "unknown_model_is_reported";
    expect_failure(
        CHECK,
        backend
            .chat(
                fixture.tier,
                chat_request(&fixture.missing_model, NonZeroU32::MIN),
            )
            .await,
        "ModelNotFound",
        |error| matches!(error, InferenceError::ModelNotFound(_)),
    )
}

async fn dropped_stream_leaves_backend_usable(
    backend: &dyn InferenceBackend,
    fixture: &InferenceFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "dropped_stream_leaves_backend_usable";
    let mut abandoned = backend
        .chat(fixture.tier, chat_request(&fixture.chat_model, LONG_ANSWER))
        .await
        .during(CHECK)?;
    abandoned.next().await.transpose().during(CHECK)?;
    drop(abandoned);
    let stream = backend
        .chat(fixture.tier, chat_request(&fixture.chat_model, LONG_ANSWER))
        .await
        .during(CHECK)?;
    finish_of(&collect(stream, CHECK).await?, CHECK).map(|_| ())
}

fn chat_request(model: &ModelId, max_tokens: NonZeroU32) -> ChatRequest {
    ChatRequest {
        model: model.clone(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "Explain in one sentence what a GPU is.".to_owned(),
            images: Vec::new(),
        }],
        max_tokens,
        thinking: Thinking::ModelDefault,
        user: None,
    }
}

async fn collect(
    stream: TokenStream,
    check: &'static str,
) -> Result<Vec<StreamEvent>, ContractViolation> {
    stream.try_collect().await.during(check)
}

fn finish_of(events: &[StreamEvent], check: &'static str) -> Result<Finish, ContractViolation> {
    match events.last() {
        Some(StreamEvent::Finished(finish)) => Ok(*finish),
        _ => Err(ContractViolation::new(
            check,
            "the stream did not end with a finish",
        )),
    }
}
