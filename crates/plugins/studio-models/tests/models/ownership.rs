use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::workload::WorkloadPhase;

use crate::support::{NAMESPACE, TestResult, WEIGHTS, expect, studio, text};

#[tokio::test]
async fn nobody_else_can_list_see_change_or_start_a_researchers_model() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let other = studio.researcher().await?;
    let model = studio.uploaded(&owner, "Qwen tutor").await?;
    let booking = studio.book(&other, 40)?;

    let listed = studio.send(&other, Method::GET, "/models", None).await?;
    let seen = studio
        .send(&other, Method::GET, &format!("/models/{model}"), None)
        .await?;
    let sent = studio
        .put_part(&other, &model, "model.safetensors", 0, WEIGHTS)
        .await?;
    let started = studio
        .send(
            &other,
            Method::POST,
            &format!("/models/{model}/engine"),
            Some(&json!({ "booking": booking })),
        )
        .await?;
    let asked = studio
        .send(
            &other,
            Method::POST,
            &format!("/models/{model}/requests"),
            Some(&json!({
                "name": "stolen", "source": "x", "licence": "MIT",
                "audience": "researchers", "reason": "x"
            })),
        )
        .await?;
    let removed = studio
        .send(&other, Method::DELETE, &format!("/models/{model}"), None)
        .await?;

    expect(&listed, StatusCode::OK)?;
    assert_eq!(listed.body["models"].as_array().map(Vec::len), Some(0));
    for answer in [&seen, &sent, &started, &asked, &removed] {
        expect(answer, StatusCode::NOT_FOUND)?;
    }
    assert_eq!(
        studio.detail(&owner, &model).await?["state"],
        json!("ready")
    );
    Ok(())
}

#[tokio::test]
async fn only_the_owner_can_call_a_private_engine() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let other = studio.researcher().await?;
    let model = studio.uploaded(&owner, "Qwen tutor").await?;
    let booking = studio.book(&owner, 40)?;
    let started = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/engine"),
            Some(&json!({ "booking": booking })),
        )
        .await?;
    expect(&started, StatusCode::CREATED)?;
    let engine = text(&started.body["id"])?;
    let workload = WorkloadName::new(format!(
        "private-model-{}",
        uuid::Uuid::parse_str(&engine)?.simple()
    ))?;
    let namespace = Namespace::new(NAMESPACE)?;
    let now = studio.now();

    let before = studio
        .engines
        .engine(owner.id, "private/qwen-tutor", now)
        .await?;
    studio
        .compute
        .set_phase(&namespace, &workload, WorkloadPhase::Running);
    studio
        .compute
        .set_address(&namespace, &workload, "10.42.0.7");
    let reached = studio
        .engines
        .engine(owner.id, "private/qwen-tutor", now)
        .await?;
    let others = studio
        .engines
        .engine(other.id, "private/qwen-tutor", now)
        .await?;
    let others_list = studio.engines.running(other.id, now).await?;
    let owners_list = studio.engines.running(owner.id, now).await?;

    assert!(before.is_none());
    assert_eq!(
        reached.map(|engine| engine.base_url),
        Some("http://10.42.0.7:8000/v1".to_owned())
    );
    assert!(others.is_none());
    assert_eq!(others_list.len(), 0);
    assert_eq!(owners_list, ["private/qwen-tutor"]);
    Ok(())
}

#[tokio::test]
async fn people_without_the_permission_are_turned_away() -> TestResult {
    let studio = studio().await?;
    let student = studio.person(&[]).await?;
    let researcher = studio.researcher().await?;

    let listed = studio.send(&student, Method::GET, "/models", None).await?;
    let reviewed = studio
        .send(&researcher, Method::GET, "/requests", None)
        .await?;
    let approved = studio
        .send(
            &researcher,
            Method::POST,
            &format!("/requests/{}/approve", uuid::Uuid::now_v7()),
            None,
        )
        .await?;

    for answer in [&listed, &reviewed, &approved] {
        expect(answer, StatusCode::FORBIDDEN)?;
    }
    Ok(())
}
