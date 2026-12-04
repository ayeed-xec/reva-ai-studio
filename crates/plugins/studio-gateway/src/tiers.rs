use studio_plugin::Caller;
use studio_ports::inference::{
    InferenceBackend, InferenceError, ModelId, ModelInfo, ModelKind, Tier,
};

use crate::USE_RESEARCH_MODELS;
use crate::domain::ModelOff;
use crate::error::GatewayError;

const STUDENT: &[Tier] = &[Tier::Student];
const BOTH: &[Tier] = &[Tier::Student, Tier::Researcher];

pub fn reachable(caller: &Caller, lab_token: bool) -> &'static [Tier] {
    if !lab_token && caller.holds(USE_RESEARCH_MODELS) {
        BOTH
    } else {
        STUDENT
    }
}

pub async fn offered(
    inference: &dyn InferenceBackend,
    tiers: &[Tier],
    off: &[ModelOff],
) -> Result<Vec<(Tier, ModelInfo)>, InferenceError> {
    let mut models: Vec<(Tier, ModelInfo)> = Vec::new();
    let mut failure = None;
    for &tier in tiers {
        match inference.models(tier).await {
            Ok(listed) => {
                for model in listed {
                    let turned_off = off.iter().any(|entry| entry.model == model.id.as_str());
                    if !turned_off && !models.iter().any(|(_, seen)| seen.id == model.id) {
                        models.push((tier, model));
                    }
                }
            }
            Err(error) => {
                tracing::warn!(?tier, %error, "a model tier could not be listed");
                failure = Some(error);
            }
        }
    }
    models.sort_by_key(|(_, model)| model.kind == ModelKind::Embedding);
    match failure {
        Some(error) if models.is_empty() => Err(error),
        _ => Ok(models),
    }
}

pub async fn embedding_tier(
    inference: &dyn InferenceBackend,
    tiers: &[Tier],
    model: &ModelId,
) -> Result<Tier, GatewayError> {
    let mut failure = None;
    let mut chat = false;
    for &tier in tiers.iter().rev() {
        match inference.models(tier).await {
            Ok(listed) => match listed.iter().find(|info| info.id == *model) {
                Some(info) if info.kind == ModelKind::Embedding => return Ok(tier),
                Some(_) => chat = true,
                None => {}
            },
            Err(error) => failure = Some(error),
        }
    }
    if chat {
        return Err(GatewayError::NotAnEmbeddingModel(model.clone()));
    }
    Err(failure
        .unwrap_or_else(|| InferenceError::ModelNotFound(model.clone()))
        .into())
}

pub async fn serving(
    inference: &dyn InferenceBackend,
    tiers: &[Tier],
    model: &ModelId,
) -> Result<Tier, InferenceError> {
    if tiers == STUDENT {
        return Ok(Tier::Student);
    }
    let mut failure = None;
    for &tier in tiers {
        match inference.models(tier).await {
            Ok(listed) => {
                if listed
                    .iter()
                    .any(|info| info.kind == ModelKind::Chat && info.id == *model)
                {
                    return Ok(tier);
                }
            }
            Err(error) => failure = Some(error),
        }
    }
    Err(failure.unwrap_or_else(|| InferenceError::ModelNotFound(model.clone())))
}
