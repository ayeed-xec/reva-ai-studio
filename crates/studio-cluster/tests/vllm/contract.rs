use studio_ports::contract::inference::{InferenceFixture, run};
use studio_ports::inference::{InferenceBackend, ModelKind, Tier};

use crate::support::{RESEARCHER_KEY, STUDENT_KEY, Seen, TestResult, model, started};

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
            },
            Seen {
                path: "/researcher/v1/models".to_owned(),
                authorization: Some(format!("Bearer {RESEARCHER_KEY}")),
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
