use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use studio_plugin::{PluginState, UserId};
use studio_ports::inference::{InferenceError, ModelId, Tier, TokenStream};
use studio_ports::metering::{ChatMeter, MeteredChat, MeteringError};
use tokio::time::Instant;
use uuid::Uuid;

use crate::budget;
use crate::domain::{Outcome, RequestKind, Source, estimated_tokens, fit_conversation};
use crate::error::GatewayError;
use crate::gateway::Gateway;
use crate::metering::{Draft, MeteredStream, Trace, chat_prompt};
use crate::store;

pub struct GatewayMeter {
    gateway: Arc<Gateway>,
}

impl GatewayMeter {
    pub(crate) fn new(gateway: Arc<Gateway>) -> Self {
        Self { gateway }
    }
}

fn refused(error: GatewayError) -> MeteringError {
    match error {
        GatewayError::OverBudget {
            message,
            retry_after,
        } => MeteringError::OverBudget {
            message,
            retry_after,
        },
        GatewayError::Inference(error) => MeteringError::Inference(error),
        other => MeteringError::Unavailable(other.to_string()),
    }
}

#[async_trait]
impl ChatMeter<PluginState> for GatewayMeter {
    async fn chat(
        &self,
        state: &PluginState,
        chat: MeteredChat,
    ) -> Result<TokenStream, MeteringError> {
        let arrived = Instant::now();
        let at = state.clock.now();
        let user = UserId::from_uuid(chat.user);
        let mut request = chat.request;
        if !self.available(state, &request.model).await? {
            return Err(MeteringError::Inference(InferenceError::ModelNotFound(
                request.model.clone(),
            )));
        }
        if chat.tier == Tier::Student {
            let pool = state.db.pool();
            let settings = self.gateway.settings(pool).await.map_err(refused)?;
            let caps = store::personal_caps(pool, user)
                .await
                .map_err(refused)?
                .unwrap_or(settings.playground_caps);
            request.messages = fit_conversation(request.messages, caps.prompt_tokens)
                .map_err(|over| MeteringError::Unavailable(format!("The conversation is about {} tokens; the limit is {}. Start a new chat to continue.", over.estimated, over.cap)))?;
            request.max_tokens = request.max_tokens.min(caps.completion_tokens);
        }
        let prompt_estimate = request
            .messages
            .iter()
            .map(|message| estimated_tokens(&message.content))
            .fold(0, u32::saturating_add);
        let mut draft = Draft {
            state: state.clone(),
            id: Uuid::now_v7(),
            user,
            lab: None,
            priority: None,
            model: request.model.as_str().to_owned(),
            kind: RequestKind::Chat,
            source: Source::Chat,
            tier: Some(chat.tier),
            access_key: None,
            hold: None,
            requested: Some(request.max_tokens),
            granted: Some(request.max_tokens),
            prompt_estimate,
            arrived,
            at,
            trace: Trace::new(&self.gateway.traces, || chat_prompt(&request.messages)),
        };
        match budget::reserve(state, user, at, prompt_estimate, request.max_tokens).await {
            Ok(budgeted) => {
                draft.hold = budgeted.hold;
                draft.granted = Some(budgeted.output);
                request.max_tokens = budgeted.output;
            }
            Err(error) => {
                draft
                    .because(&error)
                    .unanswered(Outcome::Refused, arrived.elapsed());
                return Err(refused(error));
            }
        }
        match self.gateway.inference.chat(chat.tier, request).await {
            Ok(tokens) => Ok(Box::pin(MeteredStream::new(
                tokens,
                None,
                draft,
                Duration::ZERO,
            ))),
            Err(error) => {
                draft
                    .because(&error)
                    .unanswered(Outcome::Failed, Duration::ZERO);
                Err(MeteringError::Inference(error))
            }
        }
    }

    async fn available(&self, state: &PluginState, model: &ModelId) -> Result<bool, MeteringError> {
        let off = store::models_off(state.db.pool()).await.map_err(refused)?;
        if off.iter().any(|entry| entry.model == model.as_str()) {
            return Ok(false);
        }
        Ok(!self.gateway.private.withheld(model).await?)
    }
}
