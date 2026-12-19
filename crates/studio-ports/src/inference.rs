//! OpenAI-compatible inference served by the vLLM routers.

mod tools;

use std::num::NonZeroU32;

use async_trait::async_trait;
use futures::stream::BoxStream;
use thiserror::Error;
use uuid::Uuid;

pub use self::tools::{
    ToolCall, ToolCallDelta, ToolChatError, ToolChatMessage, ToolChatRequest, ToolChoice,
    ToolDefinition, ToolFinish, ToolFinishReason, ToolStreamEvent, ToolTokenStream,
};
use crate::value::{InvalidValue, text_value};

/// Chat, completions, embeddings and the model list for both router tiers.
///
/// Chat and completions stream: the returned [`TokenStream`] yields text as
/// the router produces it and ends with exactly one [`StreamEvent::Finished`].
/// Dropping the stream cancels the request upstream.
///
/// ```
/// use futures::TryStreamExt;
/// use studio_ports::fakes::ScriptedInference;
/// use studio_ports::inference::{
///     ChatMessage, ChatRequest, InferenceBackend, ModelId, Role, StreamEvent, Thinking, Tier,
/// };
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let model = ModelId::new("student-chat")?;
/// let backend = ScriptedInference::new()
///     .with_chat_model(Tier::Student, model.clone())
///     .with_reply(["Hello", " there"]);
/// let request = ChatRequest {
///     model,
///     messages: vec![ChatMessage { role: Role::User, content: "Hi".to_owned(), images: Vec::new() }],
///     max_tokens: 64.try_into()?,
///     thinking: Thinking::ModelDefault,
///     user: None,
/// };
/// let events: Vec<StreamEvent> = backend.chat(Tier::Student, request).await?.try_collect().await?;
/// assert_eq!(events.len(), 3);
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait InferenceBackend: Send + Sync {
    /// Lists the models served on `tier`.
    async fn models(&self, tier: Tier) -> Result<Vec<ModelInfo>, InferenceError>;

    /// Starts a streamed chat completion.
    async fn chat(&self, tier: Tier, request: ChatRequest) -> Result<TokenStream, InferenceError>;

    /// Starts a streamed chat completion in which the model may call tools.
    ///
    /// The stream yields text and pieces of tool calls as the router produces
    /// them and ends with exactly one [`ToolStreamEvent::Finished`].
    async fn chat_with_tools(
        &self,
        tier: Tier,
        request: ToolChatRequest,
    ) -> Result<ToolTokenStream, ToolChatError>;

    /// Starts a streamed text completion.
    async fn complete(
        &self,
        tier: Tier,
        request: CompletionRequest,
    ) -> Result<TokenStream, InferenceError>;

    /// Embeds each input, returning one vector per input in the same order.
    async fn embed(
        &self,
        tier: Tier,
        request: EmbeddingRequest,
    ) -> Result<Embeddings, InferenceError>;
}

/// The events of one streamed answer.
///
/// ```
/// use futures::stream::{self, StreamExt};
/// use studio_ports::inference::{StreamEvent, TokenStream};
///
/// let stream: TokenStream = stream::iter([Ok(StreamEvent::Token("Hi".to_owned()))]).boxed();
/// # drop(stream);
/// ```
pub type TokenStream = BoxStream<'static, Result<StreamEvent, InferenceError>>;

/// The router tier a request is sent to.
///
/// ```
/// use studio_ports::inference::Tier;
///
/// assert_ne!(Tier::Student, Tier::Researcher);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    /// The router behind `/student/v1`.
    Student,
    /// The router behind `/researcher/v1`.
    Researcher,
}

/// The name a router serves a model under.
///
/// ```
/// use studio_ports::inference::ModelId;
///
/// assert!(ModelId::new("student-embed").is_ok());
/// assert!(ModelId::new(" ").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModelId(String);

impl ModelId {
    /// Accepts any name without whitespace.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] when `value` is empty or contains whitespace.
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        if value.is_empty() || value.contains(char::is_whitespace) {
            Err(InvalidValue::new(
                "model id",
                value,
                "it must be a non-empty name without spaces",
            ))
        } else {
            Ok(Self(value))
        }
    }
}

text_value!(ModelId);

/// A model listed by a router.
///
/// ```
/// use studio_ports::inference::{ModelId, ModelInfo, ModelKind};
///
/// let model = ModelInfo { id: ModelId::new("student-embed")?, kind: ModelKind::Embedding, vision: false, context_tokens: None };
/// assert_eq!(model.kind, ModelKind::Embedding);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// The name to send in requests.
    pub id: ModelId,
    /// What the model serves.
    pub kind: ModelKind,
    /// Whether the model reads images, as the operator configured it.
    pub vision: bool,
    /// How many tokens the model reads at once, prompt and answer together, when the router says.
    pub context_tokens: Option<NonZeroU32>,
}

/// What a model serves.
///
/// ```
/// use studio_ports::inference::ModelKind;
///
/// assert_ne!(ModelKind::Chat, ModelKind::Embedding);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelKind {
    /// Chat and text completions.
    Chat,
    /// Embedding vectors.
    Embedding,
}

/// Who wrote a chat message.
///
/// ```
/// use studio_ports::inference::Role;
///
/// assert_ne!(Role::System, Role::User);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// Instructions set by the lab.
    System,
    /// The person's message.
    User,
    /// An earlier answer from the model.
    Assistant,
}

/// One message of a chat conversation.
///
/// ```
/// use studio_ports::inference::{ChatMessage, Role};
///
/// let message = ChatMessage { role: Role::User, content: "What is a tensor?".to_owned(), images: Vec::new() };
/// assert_eq!(message.role, Role::User);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    /// Who wrote the message.
    pub role: Role,
    /// The message text.
    pub content: String,
    /// Images as `data:` URLs, sent only to a model that reads images.
    pub images: Vec<String>,
}

/// Whether a reasoning model thinks before it answers.
///
/// Thinking is counted against `max_tokens`, so a model that thinks can use
/// up the limit before it writes any answer.
///
/// ```
/// use studio_ports::inference::Thinking;
///
/// assert_ne!(Thinking::Off, Thinking::ModelDefault);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Thinking {
    /// The request says nothing, so the model does what it was started to do.
    ModelDefault,
    /// The model is told to answer without thinking first.
    Off,
    /// The model is told to think before it answers.
    On,
}

/// A chat completion request.
///
/// ```
/// use studio_ports::inference::{ChatRequest, ModelId, Thinking};
///
/// let request = ChatRequest {
///     model: ModelId::new("student-chat")?,
///     messages: Vec::new(),
///     max_tokens: 128.try_into()?,
///     thinking: Thinking::Off,
///     user: Some(uuid::Uuid::nil()),
/// };
/// assert_eq!(request.max_tokens.get(), 128);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRequest {
    /// The model to answer with.
    pub model: ModelId,
    /// The conversation so far.
    pub messages: Vec<ChatMessage>,
    /// The most tokens the answer may have.
    pub max_tokens: NonZeroU32,
    /// Whether the model thinks before it answers.
    pub thinking: Thinking,
    /// The person asking, so the router sends each person's requests to the same engine;
    /// `None` for work that no person asked for.
    pub user: Option<Uuid>,
}

/// How an answer is sampled, for the choices an API caller may make.
///
/// Every field left at its default leaves that choice to the model server.
///
/// ```
/// use studio_ports::inference::Sampling;
///
/// let sampling = Sampling { temperature: Some(0.2), stop: vec!["\n\n".to_owned()], ..Sampling::default() };
/// assert!(!sampling.is_default());
/// assert!(Sampling::default().is_default());
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sampling {
    /// How random the answer is, from 0 to 2.
    pub temperature: Option<f64>,
    /// The share of probability mass the next token is drawn from, above 0 and at most 1.
    pub top_p: Option<f64>,
    /// How many of the likeliest tokens the next token is drawn from.
    pub top_k: Option<u32>,
    /// Texts that end the answer when the model writes them; they are not sent back.
    pub stop: Vec<String>,
    /// A seed for repeatable sampling.
    pub seed: Option<i64>,
    /// The JSON text of a `response_format`, in the shape the chat completions API takes.
    pub response_format: Option<String>,
    /// The most tokens the model may think before it answers.
    pub thinking_budget: Option<NonZeroU32>,
}

impl Sampling {
    /// Whether every choice is left to the model server.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A text completion request.
///
/// ```
/// use studio_ports::inference::{CompletionRequest, ModelId, Sampling};
///
/// let request = CompletionRequest {
///     model: ModelId::new("student-chat")?,
///     prompt: "def add(a, b):".to_owned(),
///     max_tokens: 32.try_into()?,
///     sampling: Sampling::default(),
///     user: None,
/// };
/// assert!(request.prompt.starts_with("def"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct CompletionRequest {
    /// The model to answer with.
    pub model: ModelId,
    /// The text to continue.
    pub prompt: String,
    /// The most tokens the continuation may have.
    pub max_tokens: NonZeroU32,
    /// How the continuation is sampled.
    pub sampling: Sampling,
    /// The person asking, so the router sends each person's requests to the same engine;
    /// `None` for work that no person asked for.
    pub user: Option<Uuid>,
}

/// An embedding request.
///
/// ```
/// use studio_ports::inference::{EmbeddingRequest, ModelId};
///
/// let request = EmbeddingRequest {
///     model: ModelId::new("student-embed")?,
///     inputs: vec!["first passage".to_owned(), "second passage".to_owned()],
///     user: None,
/// };
/// assert_eq!(request.inputs.len(), 2);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddingRequest {
    /// The embedding model.
    pub model: ModelId,
    /// The texts to embed.
    pub inputs: Vec<String>,
    /// The person asking, so the router sends each person's requests to the same engine;
    /// `None` for work that no person asked for.
    pub user: Option<Uuid>,
}

/// The embedding vector of one input.
///
/// ```
/// use studio_ports::inference::Embedding;
///
/// let embedding = Embedding { values: vec![0.25, 0.5] };
/// assert_eq!(embedding.values.len(), 2);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Embedding {
    /// The vector components.
    pub values: Vec<f32>,
}

/// The answer to an embedding request.
///
/// ```
/// use studio_ports::inference::{Embedding, Embeddings};
///
/// let answer = Embeddings { vectors: vec![Embedding { values: vec![0.25] }], prompt_tokens: Some(3) };
/// assert_eq!(answer.vectors.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Embeddings {
    /// One vector per input, in the order of the inputs.
    pub vectors: Vec<Embedding>,
    /// The input tokens the router counted, when it reported them.
    pub prompt_tokens: Option<u32>,
}

/// One event of a streamed answer.
///
/// ```
/// use studio_ports::inference::{Finish, FinishReason, StreamEvent, Usage};
///
/// let last = StreamEvent::Finished(Finish {
///     reason: FinishReason::Stop,
///     usage: Usage { prompt_tokens: 12, completion_tokens: 40 },
/// });
/// assert!(matches!(last, StreamEvent::Finished(_)));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// Text produced by the model, forwarded as it arrives.
    Token(String),
    /// The end of the answer; always the last event.
    Finished(Finish),
}

/// How an answer ended and what it cost.
///
/// ```
/// use studio_ports::inference::{Finish, FinishReason, Usage};
///
/// let finish = Finish { reason: FinishReason::Length, usage: Usage { prompt_tokens: 9, completion_tokens: 128 } };
/// assert_eq!(finish.reason, FinishReason::Length);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finish {
    /// Why the model stopped.
    pub reason: FinishReason,
    /// Token counts reported by the router.
    pub usage: Usage,
}

/// Why the model stopped producing tokens.
///
/// ```
/// use studio_ports::inference::FinishReason;
///
/// assert_ne!(FinishReason::Stop, FinishReason::Length);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FinishReason {
    /// The model ended the answer itself.
    Stop,
    /// The answer reached `max_tokens`.
    Length,
}

/// Token counts for one request.
///
/// ```
/// use studio_ports::inference::Usage;
///
/// let usage = Usage { prompt_tokens: 512, completion_tokens: 128 };
/// assert_eq!(usage.prompt_tokens + usage.completion_tokens, 640);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Usage {
    /// Tokens in the prompt or conversation.
    pub prompt_tokens: u32,
    /// Tokens in the answer.
    pub completion_tokens: u32,
}

/// Why an inference request failed.
///
/// ```
/// use studio_ports::inference::{InferenceError, ModelId};
///
/// let error = InferenceError::ModelNotFound(ModelId::new("retired-model")?);
/// assert!(error.to_string().contains("retired-model"));
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InferenceError {
    /// The router could not be reached or answered with a server error.
    #[error("the inference service could not be reached ({0}); try the request again shortly")]
    Unavailable(String),
    /// The model is not served on the requested tier.
    #[error("model `{0}` is not served here; choose one from the model list")]
    ModelNotFound(ModelId),
    /// The router refused the request as invalid.
    #[error("the inference service refused the request ({0}); check the model and the message")]
    Rejected(String),
    /// The stream broke after it had started.
    #[error("the answer stopped part way ({0}); send the request again")]
    Interrupted(String),
}
