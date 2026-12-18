use std::error::Error;
use std::num::NonZeroU32;
use std::time::Duration;

use reqwest::{Client, RequestBuilder, StatusCode};
use sha2::{Digest, Sha256};
use studio_ports::inference::{InferenceError, ModelId, ModelInfo, ModelKind, Tier};
use studio_ports::value::SecretText;
use url::Url;
use uuid::Uuid;

use super::config::{RouterSetupError, TierRoute, api_base, tier_name};
use super::wire::ModelList;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Operation {
    Models,
    Chat,
    Completion,
    Embedding,
}

impl Operation {
    fn path(self) -> &'static str {
        match self {
            Self::Models => "models",
            Self::Chat => "chat/completions",
            Self::Completion => "completions",
            Self::Embedding => "embeddings",
        }
    }
}

pub(super) const SESSION_HEADER: &str = "x-user-id";
const SESSION_DOMAIN: &[u8] = b"reva-ai-studio router session\0";
const SESSION_BYTES: usize = 16;

pub(super) fn session_key(user: Uuid) -> String {
    let digest = Sha256::new()
        .chain_update(SESSION_DOMAIN)
        .chain_update(user.as_bytes())
        .finalize();
    hex::encode(&digest[..SESSION_BYTES])
}

const EMBEDDER_FAMILIES: [&str; 6] = [
    "bge-",
    "e5-",
    "gte-",
    "multilingual-e5",
    "all-minilm",
    "all-mpnet",
];

fn embedder_name(name: &str) -> bool {
    let name = name.to_lowercase();
    let model = name.rsplit('/').next().unwrap_or(&name);
    model.contains("embed")
        || EMBEDDER_FAMILIES
            .iter()
            .any(|family| model.starts_with(family))
}

pub(super) struct Route {
    tier: &'static str,
    models: Url,
    chat: Url,
    completions: Url,
    embeddings: Url,
    key: SecretText,
    embedding_models: Vec<ModelId>,
    vision_models: Vec<ModelId>,
}

impl Route {
    pub(super) fn new(tier: Tier, config: TierRoute) -> Result<Self, RouterSetupError> {
        let base = api_base(tier, &config.base_url)?;
        let join = |operation: Operation| {
            base.join(operation.path())
                .map_err(|source| RouterSetupError::NotABase {
                    tier: tier_name(tier),
                    url: config.base_url.clone(),
                    source,
                })
        };
        Ok(Self {
            tier: tier_name(tier),
            models: join(Operation::Models)?,
            chat: join(Operation::Chat)?,
            completions: join(Operation::Completion)?,
            embeddings: join(Operation::Embedding)?,
            key: config.key,
            embedding_models: config.embedding_models,
            vision_models: config.vision_models,
        })
    }

    pub(super) fn request(
        &self,
        http: &Client,
        operation: Operation,
        user: Option<Uuid>,
    ) -> RequestBuilder {
        let builder = match operation {
            Operation::Models => http.get(self.models.clone()),
            Operation::Chat => http.post(self.chat.clone()),
            Operation::Completion => http.post(self.completions.clone()),
            Operation::Embedding => http.post(self.embeddings.clone()),
        };
        let builder = builder.bearer_auth(self.key.expose());
        match user {
            Some(user) => builder.header(SESSION_HEADER, session_key(user)),
            None => builder,
        }
    }

    pub(super) fn describe(&self, list: ModelList) -> Vec<ModelInfo> {
        list.data
            .into_iter()
            .filter_map(|card| match ModelId::new(card.id) {
                Ok(id) => Some(ModelInfo {
                    kind: if self.embedding_models.contains(&id)
                        || embedder_name(id.as_str())
                        || card.root.as_deref().is_some_and(embedder_name)
                    {
                        ModelKind::Embedding
                    } else {
                        ModelKind::Chat
                    },
                    vision: self.vision_models.contains(&id),
                    context_tokens: card.max_model_len.and_then(NonZeroU32::new),
                    id,
                }),
                Err(refused) => {
                    tracing::warn!(tier = self.tier, %refused, "skipped a model the router listed");
                    None
                }
            })
            .collect()
    }

    pub(super) fn unreachable(&self, error: &reqwest::Error) -> InferenceError {
        let mut detail = error.to_string();
        let mut source = error.source();
        while let Some(cause) = source {
            detail = format!("{detail}: {cause}");
            source = cause.source();
        }
        InferenceError::Unavailable(format!("cannot reach the {} router: {detail}", self.tier))
    }

    pub(super) fn silent(&self, waited: Duration) -> InferenceError {
        InferenceError::Unavailable(format!(
            "the {} router did not answer within {waited:?}",
            self.tier
        ))
    }

    pub(super) fn malformed(&self, operation: Operation, detail: &str) -> InferenceError {
        InferenceError::Unavailable(format!(
            "the {} router sent an unreadable answer to {}: {detail}",
            self.tier,
            operation.path()
        ))
    }

    pub(super) fn refusal(
        &self,
        operation: Operation,
        status: StatusCode,
        detail: String,
    ) -> InferenceError {
        let tier = self.tier;
        match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                tracing::error!(tier, %status, "the router refused REVA AI Studio's key");
                InferenceError::Unavailable(format!(
                    "the {tier} router refused REVA AI Studio's key (HTTP {status}); an administrator must replace the {tier} router key"
                ))
            }
            StatusCode::NOT_FOUND if operation == Operation::Embedding => InferenceError::Rejected(
                format!("embeddings are not available on the {tier} tier yet"),
            ),
            StatusCode::NOT_FOUND => InferenceError::Unavailable(format!(
                "the {tier} router has no {} endpoint; check the {tier} router URL in the configuration",
                operation.path()
            )),
            StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => {
                InferenceError::Rejected(detail)
            }
            _ => InferenceError::Unavailable(format!(
                "the {tier} router answered HTTP {status}: {detail}"
            )),
        }
    }
}
