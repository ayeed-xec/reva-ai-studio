use std::sync::Arc;

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_gateway::PrivateModels;
use studio_plugin::{Caller, UserId};
use studio_ports::fakes::ScriptedInference;
use studio_ports::inference::{InferenceBackend, InferenceError, ModelId, Tier};

use crate::support::{
    Failure, RESEARCH_MODEL, TestResult, both_tiers, lab_with_private, labs_open_to_everyone,
    researcher,
};

const PRIVATE: &str = "private/qwen-tutor";
const RETIRED: &str = "retired-share";

struct OneEngine {
    owner: UserId,
    engine: Arc<dyn InferenceBackend>,
}

#[async_trait]
impl PrivateModels for OneEngine {
    async fn owned(&self, owner: UserId) -> Result<Vec<ModelId>, InferenceError> {
        if owner == self.owner {
            Ok(vec![ModelId::new(PRIVATE).map_err(|error| {
                InferenceError::Unavailable(error.to_string())
            })?])
        } else {
            Ok(Vec::new())
        }
    }

    async fn engine(
        &self,
        owner: UserId,
        model: &ModelId,
    ) -> Result<Option<Arc<dyn InferenceBackend>>, InferenceError> {
        Ok((owner == self.owner && model.as_str() == PRIVATE).then(|| Arc::clone(&self.engine)))
    }

    async fn withheld(&self, model: &ModelId) -> Result<bool, InferenceError> {
        Ok(model.as_str() == RETIRED)
    }
}

fn private_engine(owner: &Caller) -> Result<OneEngine, Failure> {
    Ok(OneEngine {
        owner: owner.user(),
        engine: Arc::new(
            ScriptedInference::new()
                .with_chat_model(Tier::Researcher, ModelId::new(PRIVATE)?)
                .with_reply(["Private", " answer."]),
        ),
    })
}

fn ask(model: &str) -> serde_json::Value {
    json!({ "model": model, "messages": [{ "role": "user", "content": "Hello" }], "stream": false })
}

#[tokio::test]
async fn only_the_owner_reaches_their_private_engine() -> TestResult {
    let owner = researcher();
    let other = researcher();
    let shared = both_tiers()?.with_chat_model(Tier::Researcher, ModelId::new(RETIRED)?);
    let lab = lab_with_private(
        Arc::new(shared),
        Arc::new(labs_open_to_everyone()),
        Arc::new(private_engine(&owner)?),
    )
    .await?;

    let answered = lab.ask(&owner, &ask(PRIVATE), None).await?;
    let refused = lab.ask(&other, &ask(PRIVATE), None).await?;
    let shared_still = lab.ask(&owner, &ask(RESEARCH_MODEL), None).await?;

    assert_eq!(answered.status, StatusCode::OK, "{}", answered.text);
    assert!(
        answered.text.contains("Private answer."),
        "{}",
        answered.text
    );
    assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.text);
    assert_eq!(shared_still.status, StatusCode::OK, "{}", shared_still.text);
    assert!(!shared_still.text.contains("Private answer."));
    Ok(())
}

#[tokio::test]
async fn the_model_list_offers_private_models_only_to_their_owner() -> TestResult {
    let owner = researcher();
    let other = researcher();
    let shared = both_tiers()?.with_chat_model(Tier::Researcher, ModelId::new(RETIRED)?);
    let lab = lab_with_private(
        Arc::new(shared),
        Arc::new(labs_open_to_everyone()),
        Arc::new(private_engine(&owner)?),
    )
    .await?;

    let mine = lab
        .call(&owner, Method::GET, "/api/gateway/v1/models", None)
        .await?
        .json()?;
    let theirs = lab
        .call(&other, Method::GET, "/api/gateway/v1/models", None)
        .await?
        .json()?;
    let ids = |listing: &serde_json::Value| -> Vec<String> {
        listing["data"]
            .as_array()
            .map(|models| {
                models
                    .iter()
                    .filter_map(|model| model["id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };

    assert!(ids(&mine).contains(&PRIVATE.to_owned()), "{mine}");
    assert!(!ids(&theirs).contains(&PRIVATE.to_owned()), "{theirs}");
    assert!(!ids(&mine).contains(&RETIRED.to_owned()), "{mine}");
    assert!(
        ids(&theirs).contains(&RESEARCH_MODEL.to_owned()),
        "{theirs}"
    );
    Ok(())
}

#[tokio::test]
async fn an_unpublished_shared_model_cannot_be_called() -> TestResult {
    let caller = researcher();
    let shared = both_tiers()?.with_chat_model(Tier::Researcher, ModelId::new(RETIRED)?);
    let lab = lab_with_private(
        Arc::new(shared),
        Arc::new(labs_open_to_everyone()),
        Arc::new(private_engine(&researcher())?),
    )
    .await?;

    let refused = lab.ask(&caller, &ask(RETIRED), None).await?;

    assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.text);
    Ok(())
}
