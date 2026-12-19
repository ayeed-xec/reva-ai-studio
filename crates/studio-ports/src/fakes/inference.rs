use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::num::NonZeroU32;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::{self, StreamExt};

use super::{Faults, lock};
use crate::inference::{
    ChatRequest, CompletionRequest, Embedding, EmbeddingRequest, Embeddings, Finish, FinishReason,
    InferenceBackend, InferenceError, ModelId, ModelInfo, ModelKind, StreamEvent, Thinking, Tier,
    TokenStream, ToolCall, ToolCallDelta, ToolChatError, ToolChatMessage, ToolChatRequest,
    ToolChoice, ToolFinish, ToolFinishReason, ToolStreamEvent, ToolTokenStream, Usage,
};

/// An inference backend that streams a fixed reply at a fixed speed.
///
/// Every chat or completion answers with the scripted tokens, cut at
/// `max_tokens`, one token per interval. Embeddings are derived from the
/// input text, so equal inputs embed equally.
///
/// A chat that offers tools is answered with the scripted tool calls until
/// the conversation ends with a tool result, and then with the scripted
/// tokens, the way a model first calls a tool and then reads what it returned.
///
/// ```
/// use std::time::Duration;
/// use studio_ports::fakes::ScriptedInference;
/// use studio_ports::inference::{ModelId, Tier};
///
/// let backend = ScriptedInference::new()
///     .with_chat_model(Tier::Student, ModelId::new("student-chat")?)
///     .with_reply(["A", " tensor", " is"])
///     .with_token_interval(Duration::from_millis(20));
/// # drop(backend);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
pub struct ScriptedInference {
    models: HashMap<Tier, Vec<ModelInfo>>,
    reply: Vec<String>,
    reasoning: Vec<String>,
    token_interval: Duration,
    faults: Faults<InferenceError>,
    chats: Mutex<Vec<ChatRequest>>,
    tool_calls: Vec<ToolCall>,
    tool_calling: bool,
    tool_chats: Mutex<Vec<ToolChatRequest>>,
    embeddings: Mutex<Vec<EmbeddingRequest>>,
}

const EMBEDDING_DIMENSIONS: usize = 8;
const ARGUMENT_FRAGMENT_CHARS: usize = 6;
const TOOLS_OFF: &str =
    "\"auto\" tool choice requires --enable-auto-tool-choice and --tool-call-parser to be set";

impl ScriptedInference {
    /// A backend with no models that replies "Scripted answer." instantly.
    #[must_use]
    pub fn new() -> Self {
        Self {
            models: HashMap::new(),
            reply: vec!["Scripted".to_owned(), " answer.".to_owned()],
            reasoning: Vec::new(),
            token_interval: Duration::ZERO,
            faults: Faults::new(),
            chats: Mutex::new(Vec::new()),
            tool_calls: Vec::new(),
            tool_calling: true,
            tool_chats: Mutex::new(Vec::new()),
            embeddings: Mutex::new(Vec::new()),
        }
    }

    /// Serves `model` for chat and completions on `tier`.
    #[must_use]
    pub fn with_chat_model(self, tier: Tier, model: ModelId) -> Self {
        self.with_model(tier, model, ModelKind::Chat, false)
    }

    /// Serves `model` for chat on `tier`, reading images too.
    #[must_use]
    pub fn with_vision_model(self, tier: Tier, model: ModelId) -> Self {
        self.with_model(tier, model, ModelKind::Chat, true)
    }

    /// Serves `model` for embeddings on `tier`.
    #[must_use]
    pub fn with_embedding_model(self, tier: Tier, model: ModelId) -> Self {
        self.with_model(tier, model, ModelKind::Embedding, false)
    }

    /// Lists every model served so far as reading `tokens` at once.
    #[must_use]
    pub fn with_context_tokens(mut self, tokens: NonZeroU32) -> Self {
        for info in self.models.values_mut().flatten() {
            info.context_tokens = Some(tokens);
        }
        self
    }

    /// Replies with `tokens`, in order, to every chat and completion.
    #[must_use]
    pub fn with_reply<T: Into<String>>(mut self, tokens: impl IntoIterator<Item = T>) -> Self {
        self.reply = tokens.into_iter().map(Into::into).collect();
        self
    }

    /// Thinks these tokens before the reply when a chat that may use tools asks for thinking.
    ///
    /// ```
    /// use studio_ports::fakes::ScriptedInference;
    ///
    /// let backend = ScriptedInference::new().with_reasoning(["Let me", " think."]);
    /// # drop(backend);
    /// ```
    #[must_use]
    pub fn with_reasoning<T: Into<String>>(mut self, tokens: impl IntoIterator<Item = T>) -> Self {
        self.reasoning = tokens.into_iter().map(Into::into).collect();
        self
    }

    /// Calls these tools, in order, when a chat offers tools and has no tool result to read yet.
    ///
    /// ```
    /// use studio_ports::fakes::ScriptedInference;
    /// use studio_ports::inference::ToolCall;
    ///
    /// let backend = ScriptedInference::new().with_tool_calls([ToolCall {
    ///     id: "call-1".to_owned(),
    ///     name: "read_file".to_owned(),
    ///     arguments: r#"{"path":"README.md"}"#.to_owned(),
    /// }]);
    /// # drop(backend);
    /// ```
    #[must_use]
    pub fn with_tool_calls(mut self, calls: impl IntoIterator<Item = ToolCall>) -> Self {
        self.tool_calls = calls.into_iter().collect();
        self
    }

    /// Refuses every chat that offers tools, as a model server started without tool calling does.
    #[must_use]
    pub fn without_tool_calling(mut self) -> Self {
        self.tool_calling = false;
        self
    }

    /// Waits `interval` before each streamed token.
    #[must_use]
    pub fn with_token_interval(mut self, interval: Duration) -> Self {
        self.token_interval = interval;
        self
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<InferenceError> {
        &self.faults
    }

    /// Every chat request answered so far, oldest first.
    #[must_use]
    pub fn chats(&self) -> Vec<ChatRequest> {
        lock(&self.chats).clone()
    }

    /// Every chat request that could carry tools, oldest first.
    #[must_use]
    pub fn tool_chats(&self) -> Vec<ToolChatRequest> {
        lock(&self.tool_chats).clone()
    }

    /// Every embedding request answered so far, oldest first.
    #[must_use]
    pub fn embeddings(&self) -> Vec<EmbeddingRequest> {
        lock(&self.embeddings).clone()
    }

    fn with_model(mut self, tier: Tier, id: ModelId, kind: ModelKind, vision: bool) -> Self {
        self.models.entry(tier).or_default().push(ModelInfo {
            id,
            kind,
            vision,
            context_tokens: None,
        });
        self
    }

    fn require(&self, tier: Tier, model: &ModelId, kind: ModelKind) -> Result<(), InferenceError> {
        let served = self
            .models
            .get(&tier)
            .and_then(|models| models.iter().find(|info| info.id == *model))
            .ok_or_else(|| InferenceError::ModelNotFound(model.clone()))?;
        if served.kind == kind {
            Ok(())
        } else {
            Err(InferenceError::Rejected(format!(
                "model `{model}` does not serve this kind of request"
            )))
        }
    }

    fn answer(&self, prompt_tokens: u32, max_tokens: NonZeroU32) -> TokenStream {
        let limit = usize::try_from(max_tokens.get()).unwrap_or(usize::MAX);
        let tokens: Vec<String> = self.reply.iter().take(limit).cloned().collect();
        let reason = if self.reply.len() > limit {
            FinishReason::Length
        } else {
            FinishReason::Stop
        };
        let finish = StreamEvent::Finished(Finish {
            reason,
            usage: Usage {
                prompt_tokens,
                completion_tokens: u32::try_from(tokens.len()).unwrap_or(u32::MAX),
            },
        });
        let interval = self.token_interval;
        stream::iter(tokens)
            .then(move |token| async move {
                tokio::time::sleep(interval).await;
                Ok(StreamEvent::Token(token))
            })
            .chain(stream::once(async move { Ok(finish) }))
            .boxed()
    }
}

impl ScriptedInference {
    fn replying(&self, request: &ToolChatRequest, prompt_tokens: u32) -> ToolTokenStream {
        let limit = usize::try_from(request.max_tokens.get()).unwrap_or(usize::MAX);
        let thought = if request.thinking == Thinking::On {
            self.reasoning.clone()
        } else {
            Vec::new()
        };
        let stop = self.reply.iter().position(|token| {
            request
                .sampling
                .stop
                .iter()
                .any(|stop| token.trim() == stop)
        });
        let said = &self.reply[..stop.unwrap_or(self.reply.len())];
        let events: Vec<ToolStreamEvent> = thought
            .into_iter()
            .map(ToolStreamEvent::Reasoning)
            .chain(said.iter().cloned().map(ToolStreamEvent::Token))
            .collect();
        let reason = if events.len() > limit {
            ToolFinishReason::Length
        } else if stop.is_some() {
            ToolFinishReason::StopSequence
        } else {
            ToolFinishReason::Stop
        };
        let sent: Vec<ToolStreamEvent> = events.into_iter().take(limit).collect();
        let finish = ToolStreamEvent::Finished(ToolFinish {
            reason,
            usage: Usage {
                prompt_tokens,
                completion_tokens: u32::try_from(sent.len()).unwrap_or(u32::MAX),
            },
        });
        let interval = self.token_interval;
        stream::iter(sent)
            .then(move |event| async move {
                tokio::time::sleep(interval).await;
                Ok(event)
            })
            .chain(stream::once(async move { Ok(finish) }))
            .boxed()
    }

    fn calls_for(&self, request: &ToolChatRequest) -> Vec<ToolCall> {
        let reads_a_result = matches!(
            request.messages.last(),
            Some(ToolChatMessage::Result { .. })
        );
        if request.tools.is_empty() || reads_a_result {
            return Vec::new();
        }
        let offered = |call: &&ToolCall| request.tools.iter().any(|tool| tool.name == call.name);
        let calls: Vec<ToolCall> = match &request.tool_choice {
            Some(ToolChoice::None) => Vec::new(),
            Some(ToolChoice::Function(name)) => self
                .tool_calls
                .iter()
                .filter(|call| call.name == *name)
                .cloned()
                .collect(),
            Some(ToolChoice::Auto | ToolChoice::Required) | None => {
                self.tool_calls.iter().filter(offered).cloned().collect()
            }
        };
        if request.parallel_tool_calls == Some(false) {
            calls.into_iter().take(1).collect()
        } else {
            calls
        }
    }

    fn calling(
        &self,
        calls: Vec<ToolCall>,
        prompt_tokens: u32,
        max_tokens: NonZeroU32,
    ) -> ToolTokenStream {
        let limit = usize::try_from(max_tokens.get()).unwrap_or(usize::MAX);
        let pieces: Vec<ToolCallDelta> = calls
            .into_iter()
            .zip(0_u32..)
            .flat_map(|(call, index)| pieces_of(call, index))
            .collect();
        let reason = if pieces.len() > limit {
            ToolFinishReason::Length
        } else {
            ToolFinishReason::ToolCalls
        };
        let sent: Vec<ToolCallDelta> = pieces.into_iter().take(limit).collect();
        let finish = ToolStreamEvent::Finished(ToolFinish {
            reason,
            usage: Usage {
                prompt_tokens,
                completion_tokens: u32::try_from(sent.len()).unwrap_or(u32::MAX),
            },
        });
        let interval = self.token_interval;
        stream::iter(sent)
            .then(move |piece| async move {
                tokio::time::sleep(interval).await;
                Ok(ToolStreamEvent::ToolCall(piece))
            })
            .chain(stream::once(async move { Ok(finish) }))
            .boxed()
    }
}

fn pieces_of(call: ToolCall, index: u32) -> Vec<ToolCallDelta> {
    let characters: Vec<char> = call.arguments.chars().collect();
    let opening = ToolCallDelta {
        index,
        id: Some(call.id),
        name: Some(call.name),
        arguments: String::new(),
    };
    std::iter::once(opening)
        .chain(
            characters
                .chunks(ARGUMENT_FRAGMENT_CHARS)
                .map(|fragment| ToolCallDelta {
                    index,
                    id: None,
                    name: None,
                    arguments: fragment.iter().collect(),
                }),
        )
        .collect()
}

fn tool_prompt_tokens(request: &ToolChatRequest) -> u32 {
    let messages = request.messages.iter().map(|message| {
        let calls = match message {
            ToolChatMessage::Calls { calls, .. } => calls
                .iter()
                .map(|call| word_count(&call.name).saturating_add(word_count(&call.arguments)))
                .fold(0, u32::saturating_add),
            ToolChatMessage::Text(_) | ToolChatMessage::Result { .. } => 0,
        };
        word_count(message.content()).saturating_add(calls)
    });
    let tools = request.tools.iter().map(|tool| {
        word_count(&tool.name)
            .saturating_add(tool.description.as_deref().map_or(0, word_count))
            .saturating_add(tool.parameters.as_deref().map_or(0, word_count))
    });
    messages.chain(tools).fold(0, u32::saturating_add)
}

impl Default for ScriptedInference {
    fn default() -> Self {
        Self::new()
    }
}

fn word_count(text: &str) -> u32 {
    u32::try_from(text.split_whitespace().count()).unwrap_or(u32::MAX)
}

fn embedding_of(text: &str) -> Embedding {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    let values = hasher
        .finish()
        .to_le_bytes()
        .into_iter()
        .take(EMBEDDING_DIMENSIONS)
        .map(|byte| f32::from(byte) / 255.0)
        .collect();
    Embedding { values }
}

#[async_trait]
impl InferenceBackend for ScriptedInference {
    async fn models(&self, tier: Tier) -> Result<Vec<ModelInfo>, InferenceError> {
        self.faults.admit().await?;
        Ok(self.models.get(&tier).cloned().unwrap_or_default())
    }

    async fn chat(&self, tier: Tier, request: ChatRequest) -> Result<TokenStream, InferenceError> {
        self.faults.admit().await?;
        self.require(tier, &request.model, ModelKind::Chat)?;
        lock(&self.chats).push(request.clone());
        let prompt_tokens = request
            .messages
            .iter()
            .map(|message| word_count(&message.content))
            .fold(0, u32::saturating_add);
        Ok(self.answer(prompt_tokens, request.max_tokens))
    }

    async fn chat_with_tools(
        &self,
        tier: Tier,
        request: ToolChatRequest,
    ) -> Result<ToolTokenStream, ToolChatError> {
        self.faults.admit().await?;
        self.require(tier, &request.model, ModelKind::Chat)?;
        lock(&self.tool_chats).push(request.clone());
        let offers_tools =
            !request.tools.is_empty() && request.tool_choice != Some(ToolChoice::None);
        if offers_tools && !self.tool_calling {
            return Err(ToolChatError::NotEnabled {
                model: request.model,
                detail: TOOLS_OFF.to_owned(),
            });
        }
        let prompt_tokens = tool_prompt_tokens(&request);
        let calls = self.calls_for(&request);
        if calls.is_empty() {
            Ok(self.replying(&request, prompt_tokens))
        } else {
            Ok(self.calling(calls, prompt_tokens, request.max_tokens))
        }
    }

    async fn complete(
        &self,
        tier: Tier,
        request: CompletionRequest,
    ) -> Result<TokenStream, InferenceError> {
        self.faults.admit().await?;
        self.require(tier, &request.model, ModelKind::Chat)?;
        Ok(self.answer(word_count(&request.prompt), request.max_tokens))
    }

    async fn embed(
        &self,
        tier: Tier,
        request: EmbeddingRequest,
    ) -> Result<Embeddings, InferenceError> {
        self.faults.admit().await?;
        self.require(tier, &request.model, ModelKind::Embedding)?;
        lock(&self.embeddings).push(request.clone());
        Ok(Embeddings {
            vectors: request
                .inputs
                .iter()
                .map(|input| embedding_of(input))
                .collect(),
            prompt_tokens: Some(
                request
                    .inputs
                    .iter()
                    .map(|input| word_count(input))
                    .fold(0, u32::saturating_add),
            ),
        })
    }
}
