use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use futures::TryStreamExt;
use serde::{Deserialize, Serialize};
use studio_plugin::{Job, JobHandler, PluginState};
use studio_ports::inference::{ChatMessage, ChatRequest, InferenceError, ModelKind, Role, Tier};

use crate::error::GatewayError;
use crate::gateway::Gateway;
use crate::store;

const WARM_UP_LIMIT: Duration = Duration::from_secs(120);
const WARM_UP_PROMPT: &str = "Reply with the single word ready.";

#[derive(Serialize, Deserialize)]
pub struct WarmUp;

impl Job for WarmUp {
    const KIND: &'static str = "gateway.warm_up";
}

pub fn handlers(gateway: &Arc<Gateway>) -> Vec<JobHandler> {
    let gateway = Arc::clone(gateway);
    vec![JobHandler::new(move |_: WarmUp, state: PluginState| {
        let gateway = Arc::clone(&gateway);
        async move { warm_up(&gateway, &state).await }
    })]
}

async fn warm_up(gateway: &Gateway, state: &PluginState) -> Result<(), GatewayError> {
    let off = store::models_off(state.db.pool()).await?;
    let served = within(gateway.inference.models(Tier::Student)).await??;
    for model in served.into_iter().filter(|model| {
        model.kind == ModelKind::Chat && !off.iter().any(|entry| entry.model == model.id.as_str())
    }) {
        let request = ChatRequest {
            model: model.id,
            messages: vec![ChatMessage {
                role: Role::User,
                content: WARM_UP_PROMPT.to_owned(),
            }],
            max_tokens: NonZeroU32::MIN,
        };
        let answer = within(gateway.inference.chat(Tier::Student, request)).await??;
        within(answer.try_collect::<Vec<_>>()).await??;
    }
    Ok(())
}

async fn within<T>(call: impl Future<Output = T>) -> Result<T, GatewayError> {
    tokio::time::timeout(WARM_UP_LIMIT, call)
        .await
        .map_err(|_| {
            GatewayError::from(InferenceError::Unavailable(format!(
                "the warm-up got no answer within {} seconds",
                WARM_UP_LIMIT.as_secs()
            )))
        })
}
