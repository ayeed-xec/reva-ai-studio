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
    InferenceBackend, InferenceError, ModelId, ModelInfo, ModelKind, StreamEvent, Tier,
    TokenStream, Usage,
};

/// An inference backend that streams a fixed reply at a fixed speed.
///
/// Every chat or completion answers with the scripted tokens, cut at
/// `max_tokens`, one token per interval. Embeddings are derived from the
/// input text, so equal inputs embed equally.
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
    token_interval: Duration,
    faults: Faults<InferenceError>,
    chats: Mutex<Vec<ChatRequest>>,
}

const EMBEDDING_DIMENSIONS: usize = 8;

impl ScriptedInference {
    /// A backend with no models that replies "Scripted answer." instantly.
    #[must_use]
    pub fn new() -> Self {
        Self {
            models: HashMap::new(),
            reply: vec!["Scripted".to_owned(), " answer.".to_owned()],
            token_interval: Duration::ZERO,
            faults: Faults::new(),
            chats: Mutex::new(Vec::new()),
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
