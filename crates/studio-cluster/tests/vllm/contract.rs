use std::num::NonZeroU32;

use studio_ports::contract::inference::{InferenceFixture, run};
use studio_ports::inference::{InferenceBackend, ModelKind, Tier};

use studio_cluster::vllm::VllmRouter;

use crate::support::{
    MockRouter, RESEARCHER_KEY, STUDENT_KEY, Seen, TestResult, config, model, started, tiers,
};

#[tokio::test]
async fn router_meets_the_inference_contract_on_both_tiers() -> TestResult {
    let (_mock, router) = started(|_| {}).await?;

    for (tier, name) in [(Tier::Student, "student"), (Tier::Researcher, "researcher")] {
        let fixture = InferenceFixture {
            tier,
            chat_model: model(&format!("{name}-chat"))?,
            embedding_model: model(&format!("{name}-embed"))?,
            missing_model: model("not-served")?,
        };
        run(&router, &fixture).await?;
    }
    Ok(())
}

#[tokio::test]
async fn each_tier_is_called_on_its_own_path_with_its_own_key() -> TestResult {
    let (mock, router) = started(|_| {}).await?;

    router.models(Tier::Student).await?;
    router.models(Tier::Researcher).await?;

    assert_eq!(
        mock.seen(),
        [
            Seen {
                path: "/student/v1/models".to_owned(),
                authorization: Some(format!("Bearer {STUDENT_KEY}")),
                user_id: None,
            },
            Seen {
                path: "/researcher/v1/models".to_owned(),
                authorization: Some(format!("Bearer {RESEARCHER_KEY}")),
                user_id: None,
            },
        ]
    );
    Ok(())
}

#[tokio::test]
async fn lists_only_the_configured_embedding_models_as_embedding_models() -> TestResult {
    let (_mock, router) = started(|_| {}).await?;

    let listed: Vec<(String, ModelKind)> = router
        .models(Tier::Student)
        .await?
        .into_iter()
        .map(|info| (info.id.to_string(), info.kind))
        .collect();

    assert_eq!(
        listed,
        [
            ("student-chat".to_owned(), ModelKind::Chat),
            ("student-embed".to_owned(), ModelKind::Embedding),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn treats_a_model_named_embed_as_an_embedding_model_without_being_told() -> TestResult {
    let (_mock, router) = started(|config| config.student.embedding_models.clear()).await?;

    let kinds: Vec<ModelKind> = router
        .models(Tier::Student)
        .await?
        .into_iter()
        .map(|info| info.kind)
        .collect();

    assert_eq!(kinds, [ModelKind::Chat, ModelKind::Embedding]);
    Ok(())
}

#[tokio::test]
async fn known_embedding_families_are_embedding_models_on_every_tier() -> TestResult {
    let mut served = tiers();
    for (_, tier) in &mut served {
        tier.embedding_models = vec!["bge-small-en-v1.5"];
    }
    let mock = MockRouter::start(served).await?;
    let mut settings = config(mock.base())?;
    settings.student.embedding_models.clear();
    settings.researcher.embedding_models.clear();
    let router = VllmRouter::new(reqwest::Client::new(), settings)?;

    for tier in [Tier::Student, Tier::Researcher] {
        let embedder = router
            .models(tier)
            .await?
            .into_iter()
            .find(|info| info.id.as_str() == "bge-small-en-v1.5")
            .ok_or("the embedding model was not listed")?;
        assert_eq!(embedder.kind, ModelKind::Embedding);
    }
    Ok(())
}

#[tokio::test]
async fn lists_the_default_model_first() -> TestResult {
    let (_mock, router) = started(|_| {}).await?;
    let router = router.with_default_model(model("student-embed")?);

    let first = router.models(Tier::Student).await?.remove(0);

    assert_eq!(first.id.to_string(), "student-embed");
    Ok(())
}

#[tokio::test]
async fn reads_how_many_tokens_each_model_reads_at_once_from_the_router() -> TestResult {
    let (_mock, router) = started(|_| {}).await?;

    let contexts: Vec<Option<u32>> = router
        .models(Tier::Student)
        .await?
        .into_iter()
        .map(|info| info.context_tokens.map(NonZeroU32::get))
        .collect();

    assert_eq!(contexts, [Some(8192), Some(8192)]);
    Ok(())
}
