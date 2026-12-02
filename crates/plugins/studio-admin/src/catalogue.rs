use serde::Serialize;
use studio_ports::inference::{InferenceBackend, ModelInfo, ModelKind};

use crate::switch::RouterTier;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Catalogue {
    tiers: Vec<TierModels>,
}

#[derive(Clone, Debug, Serialize)]
struct TierModels {
    tier: RouterTier,
    models: Vec<CatalogueModel>,
    problem: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
struct CatalogueModel {
    id: String,
    kind: &'static str,
}

impl From<ModelInfo> for CatalogueModel {
    fn from(model: ModelInfo) -> Self {
        Self {
            id: model.id.as_str().to_owned(),
            kind: match model.kind {
                ModelKind::Chat => "chat",
                ModelKind::Embedding => "embedding",
            },
        }
    }
}

pub(crate) async fn read(inference: &dyn InferenceBackend) -> Catalogue {
    let mut tiers = Vec::with_capacity(RouterTier::ALL.len());
    for tier in RouterTier::ALL {
        tiers.push(match inference.models(tier.port()).await {
            Ok(models) => TierModels {
                tier,
                models: models.into_iter().map(CatalogueModel::from).collect(),
                problem: None,
            },
            Err(error) => {
                tracing::warn!(%tier, %error, "the router did not list its models");
                TierModels {
                    tier,
                    models: Vec::new(),
                    problem: Some(format!(
                        "The {tier} router did not list its models: {error}"
                    )),
                }
            }
        });
    }
    Catalogue { tiers }
}
