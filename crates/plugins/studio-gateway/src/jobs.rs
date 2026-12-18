use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use futures::TryStreamExt;
use serde::{Deserialize, Serialize};
use studio_plugin::{Job, JobHandler, PluginState};
use studio_ports::inference::{
    ChatMessage, ChatRequest, InferenceError, ModelKind, Role, Thinking, Tier,
};

use crate::budget::RAW_USAGE_DAYS;
use crate::error::GatewayError;
use crate::gateway::Gateway;
use crate::keys;
use crate::metering::PruneUsage;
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
    vec![
        JobHandler::new(move |_: WarmUp, state: PluginState| {
            let gateway = Arc::clone(&gateway);
            async move { warm_up(&gateway, &state).await }
        }),
        JobHandler::new(|_: PruneUsage, state: PluginState| async move { prune(&state).await }),
    ]
}

async fn prune(state: &PluginState) -> Result<(), GatewayError> {
    let days = state.policy().number(&RAW_USAGE_DAYS);
    let before = state.clock.now().saturating_sub(time::Duration::days(days));
    let deleted = store::prune_usage(state.db.pool(), before).await?;
    keys::note_expired(state).await;
    tracing::info!(
        deleted,
        days,
        "old single-request usage rows were deleted; daily totals are kept"
    );
    Ok(())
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
                images: Vec::new(),
            }],
            max_tokens: NonZeroU32::MIN,
            thinking: Thinking::ModelDefault,
            user: None,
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
