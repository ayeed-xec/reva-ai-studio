use studio_plugin::Caller;
use studio_ports::inference::{InferenceBackend, InferenceError, ModelId, ModelKind, Tier};

use crate::USE_RESEARCH_MODELS;

const STUDENT: &[Tier] = &[Tier::Student];
const BOTH: &[Tier] = &[Tier::Student, Tier::Researcher];

pub fn reachable(caller: &Caller, lab_token: bool) -> &'static [Tier] {
    if !lab_token && caller.holds(USE_RESEARCH_MODELS) {
        BOTH
    } else {
        STUDENT
    }
}

pub async fn chat_models(
    inference: &dyn InferenceBackend,
    tiers: &[Tier],
) -> Result<Vec<(Tier, ModelId)>, InferenceError> {
    let mut models: Vec<(Tier, ModelId)> = Vec::new();
    let mut failure = None;
    for &tier in tiers {
        match inference.models(tier).await {
            Ok(listed) => {
                for model in listed {
                    if model.kind == ModelKind::Chat
                        && !models.iter().any(|(_, id)| *id == model.id)
                    {
                        models.push((tier, model.id));
                    }
                }
            }
            Err(error) => {
                tracing::warn!(?tier, %error, "a model tier could not be listed");
                failure = Some(error);
            }
        }
    }
    match failure {
        Some(error) if models.is_empty() => Err(error),
        _ => Ok(models),
    }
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
