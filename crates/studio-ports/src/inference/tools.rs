//! Chat in which the model may ask its caller to run tools.
//!
//! These types travel only through [`InferenceBackend::chat_with_tools`]. A
//! plain [`ChatRequest`] has no place for a tool, so a caller that builds one
//! can never offer tools to the model.
//!
//! [`InferenceBackend::chat_with_tools`]: super::InferenceBackend::chat_with_tools
//! [`ChatRequest`]: super::ChatRequest

use std::num::NonZeroU32;

use futures::stream::BoxStream;
use thiserror::Error;
use uuid::Uuid;

use super::{
    ChatMessage, Finish, FinishReason, InferenceError, ModelId, Sampling, StreamEvent, Thinking,
    Usage,
};

/// A function the model may ask its caller to run.
///
/// ```
/// use studio_ports::inference::ToolDefinition;
///
/// let tool = ToolDefinition {
///     name: "read_file".to_owned(),
///     description: Some("Reads a file from the project.".to_owned()),
///     parameters: Some(r#"{"type":"object","properties":{"path":{"type":"string"}}}"#.to_owned()),
///     strict: None,
/// };
/// assert_eq!(tool.name, "read_file");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDefinition {
    /// The name the model calls the function by.
    pub name: String,
    /// What the function does, in words for the model.
    pub description: Option<String>,
    /// The JSON schema of the arguments, as the JSON text the caller sent.
    pub parameters: Option<String>,
    /// Whether the caller asked for arguments that follow the schema exactly.
    pub strict: Option<bool>,
}

/// Which tools the model may call in its answer.
///
/// ```
/// use studio_ports::inference::ToolChoice;
///
/// assert_ne!(ToolChoice::Auto, ToolChoice::Required);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ToolChoice {
    /// The model answers in text and calls nothing.
    None,
    /// The model decides whether to call a tool.
    Auto,
    /// The model must call at least one tool.
    Required,
    /// The model must call the function of this name.
    Function(String),
}

/// One finished call the model made to a tool.
///
/// ```
/// use studio_ports::inference::ToolCall;
///
/// let call = ToolCall {
///     id: "call-1".to_owned(),
///     name: "read_file".to_owned(),
///     arguments: r#"{"path":"README.md"}"#.to_owned(),
/// };
/// assert!(call.arguments.contains("README.md"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    /// The id the tool result is matched to.
    pub id: String,
    /// The function the model called.
    pub name: String,
    /// The arguments as the JSON text the model wrote.
    pub arguments: String,
}

/// One message of a conversation that uses tools.
///
/// ```
/// use studio_ports::inference::{ChatMessage, Role, ToolChatMessage};
///
/// let asked = ToolChatMessage::Text(ChatMessage {
///     role: Role::User,
///     content: "Which files are here?".to_owned(),
///     images: Vec::new(),
/// });
/// let result = ToolChatMessage::Result { call_id: "call-1".to_owned(), content: "README.md".to_owned() };
/// assert_eq!(asked.content(), "Which files are here?");
/// assert_eq!(result.content(), "README.md");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolChatMessage {
    /// A system, user or assistant message in words.
    Text(ChatMessage),
    /// An earlier answer in which the model called tools.
    Calls {
        /// What the model said alongside the calls; often empty.
        content: String,
        /// The calls, in the order the model made them.
        calls: Vec<ToolCall>,
    },
    /// What a tool returned for one call.
    Result {
        /// The id of the call this answers.
        call_id: String,
        /// The tool's output.
        content: String,
    },
}

impl ToolChatMessage {
    /// The words of the message, without calls or ids.
    #[must_use]
    pub fn content(&self) -> &str {
        match self {
            Self::Text(message) => &message.content,
            Self::Calls { content, .. } | Self::Result { content, .. } => content,
        }
    }
}

/// A chat completion request that may offer tools and carry tool results.
///
/// ```
/// use studio_ports::inference::{ModelId, Sampling, Thinking, ToolChatRequest, ToolChoice};
///
/// let request = ToolChatRequest {
///     model: ModelId::new("student-chat")?,
///     messages: Vec::new(),
///     max_tokens: 512.try_into()?,
///     thinking: Thinking::ModelDefault,
///     tools: Vec::new(),
///     tool_choice: Some(ToolChoice::Auto),
///     parallel_tool_calls: None,
///     sampling: Sampling::default(),
///     user: None,
/// };
/// assert!(request.tools.is_empty());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ToolChatRequest {
    /// The model to answer with.
    pub model: ModelId,
    /// The conversation so far, tool calls and tool results included.
    pub messages: Vec<ToolChatMessage>,
    /// The most tokens the answer may have, tool call arguments included.
    pub max_tokens: NonZeroU32,
    /// Whether the model thinks before it answers.
    pub thinking: Thinking,
    /// The functions the model may call.
    pub tools: Vec<ToolDefinition>,
    /// Which tools the model may call; `None` leaves it to the model server.
    pub tool_choice: Option<ToolChoice>,
    /// Whether the model may make several calls in one answer; `None` leaves it to the model server.
    pub parallel_tool_calls: Option<bool>,
    /// How the answer is sampled; the default leaves every choice to the model server.
    pub sampling: Sampling,
    /// The person asking, so the router sends each person's requests to the same engine;
    /// `None` for work that no person asked for.
    pub user: Option<Uuid>,
}

/// A piece of one tool call, as the model writes it.
///
/// The pieces of one call share an `index`. The id and the name arrive once;
/// the arguments arrive as fragments of JSON text to join in order.
///
/// ```
/// use studio_ports::inference::ToolCallDelta;
///
/// let opening = ToolCallDelta {
///     index: 0,
///     id: Some("call-1".to_owned()),
///     name: Some("read_file".to_owned()),
///     arguments: String::new(),
/// };
/// assert_eq!(opening.index, 0);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCallDelta {
    /// Which call of the answer this piece belongs to, counted from zero.
    pub index: u32,
    /// The id of the call, when this piece carries it.
    pub id: Option<String>,
    /// The function called, when this piece carries it.
    pub name: Option<String>,
    /// The next fragment of the arguments; may be empty.
    pub arguments: String,
}

/// One event of a streamed answer that may call tools.
///
/// ```
/// use studio_ports::inference::{StreamEvent, ToolStreamEvent};
///
/// let event = ToolStreamEvent::from(StreamEvent::Token("Hi".to_owned()));
/// assert_eq!(event, ToolStreamEvent::Token("Hi".to_owned()));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolStreamEvent {
    /// Text produced by the model, forwarded as it arrives.
    Token(String),
    /// Thinking the model wrote before its answer, forwarded as it arrives.
    Reasoning(String),
    /// A piece of a tool call, forwarded as it arrives.
    ToolCall(ToolCallDelta),
    /// The end of the answer; always the last event.
    Finished(ToolFinish),
}

impl From<StreamEvent> for ToolStreamEvent {
    fn from(event: StreamEvent) -> Self {
        match event {
            StreamEvent::Token(text) => Self::Token(text),
            StreamEvent::Finished(finish) => Self::Finished(finish.into()),
        }
    }
}

/// How an answer that may call tools ended and what it cost.
///
/// ```
/// use studio_ports::inference::{ToolFinish, ToolFinishReason, Usage};
///
/// let finish = ToolFinish {
///     reason: ToolFinishReason::ToolCalls,
///     usage: Usage { prompt_tokens: 40, completion_tokens: 12 },
/// };
/// assert_eq!(finish.reason, ToolFinishReason::ToolCalls);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolFinish {
    /// Why the model stopped.
    pub reason: ToolFinishReason,
    /// Token counts reported by the router.
    pub usage: Usage,
}

impl From<Finish> for ToolFinish {
    fn from(finish: Finish) -> Self {
        Self {
            reason: finish.reason.into(),
            usage: finish.usage,
        }
    }
}

/// Why the model stopped producing tokens in an answer that may call tools.
///
/// ```
/// use studio_ports::inference::{FinishReason, ToolFinishReason};
///
/// assert_eq!(ToolFinishReason::from(FinishReason::Length), ToolFinishReason::Length);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolFinishReason {
    /// The model ended the answer itself.
    Stop,
    /// The answer reached `max_tokens`.
    Length,
    /// The model stopped to have its tool calls run.
    ToolCalls,
    /// The model wrote one of the request's stop sequences.
    StopSequence,
}

impl From<FinishReason> for ToolFinishReason {
    fn from(reason: FinishReason) -> Self {
        match reason {
            FinishReason::Stop => Self::Stop,
            FinishReason::Length => Self::Length,
        }
    }
}

/// The events of one streamed answer that may call tools.
///
/// ```
/// use futures::stream::{self, StreamExt};
/// use studio_ports::inference::{ToolStreamEvent, ToolTokenStream};
///
/// let stream: ToolTokenStream = stream::iter([Ok(ToolStreamEvent::Token("Hi".to_owned()))]).boxed();
/// # drop(stream);
/// ```
pub type ToolTokenStream = BoxStream<'static, Result<ToolStreamEvent, InferenceError>>;

/// Why a chat that uses tools could not start.
///
/// ```
/// use studio_ports::inference::{ModelId, ToolChatError};
///
/// let error = ToolChatError::NotEnabled {
///     model: ModelId::new("student-chat")?,
///     detail: "\"auto\" tool choice requires --enable-auto-tool-choice and --tool-call-parser to be set".to_owned(),
/// };
/// assert!(error.to_string().contains("--tool-call-parser"));
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ToolChatError {
    /// The model server was started without tool calling.
    #[error(
        "tool calling is not enabled on the model server for `{model}`; it must be started with --enable-auto-tool-choice and --tool-call-parser ({detail})"
    )]
    NotEnabled {
        /// The model the request named.
        model: ModelId,
        /// What the model server answered.
        detail: String,
    },
    /// The request failed as any chat request can.
    #[error(transparent)]
    Inference(#[from] InferenceError),
}
