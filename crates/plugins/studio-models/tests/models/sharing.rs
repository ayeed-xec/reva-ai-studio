use std::error::Error;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::WorkloadPhase;
use studio_models::STUDENT_PUBLISHING;
use studio_ports::inference::Tier;
use uuid::Uuid;

use crate::support::{NAMESPACE, Person, Studio, TestResult, expect, studio, text};

fn card(name: &str, audience: &str) -> Value {
    json!({
        "name": name,
        "source": "Fine-tuned from Qwen/Qwen2.5-0.5B-Instruct on the tutoring set",
        "licence": "Apache-2.0",
        "audience": audience,
        "reason": "Other research groups want to compare against it."
    })
}

async fn asked(
    studio: &Studio,
    owner: &Person,
    model: &str,
    body: &Value,
) -> Result<String, Box<dyn Error>> {
    let answer = studio
        .send(
            owner,
            Method::POST,
            &format!("/models/{model}/requests"),
            Some(body),
        )
        .await?;
    expect(&answer, StatusCode::CREATED)?;
    text(&answer.body["id"])
}

async fn review(studio: &Studio, admin: &Person) -> Result<Vec<Value>, Box<dyn Error>> {
    let answer = studio.send(admin, Method::GET, "/requests", None).await?;
    expect(&answer, StatusCode::OK)?;
    Ok(answer.body["requests"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

#[tokio::test]
async fn a_model_is_shared_only_after_an_admin_approves_and_the_files_are_copied() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let admin = studio.admin().await?;
    let model = studio.uploaded(&owner, "Qwen tutor").await?;
    let request = asked(
        &studio,
        &owner,
        &model,
        &card("Qwen Tutor v1", "researchers"),
    )
    .await?;
    let namespace = Namespace::new(NAMESPACE)?;
    let copy = WorkloadName::new(format!(
        "model-copy-{}",
        Uuid::parse_str(&request)?.simple()
    ))?;

    let waiting = review(&studio, &admin).await?;
    let early_unpublish = studio
        .send(
            &admin,
            Method::POST,
            &format!("/requests/{request}/unpublish"),
            Some(&json!({ "note": "no" })),
        )
        .await?;
    let approved = studio
        .send(
            &admin,
            Method::POST,
            &format!("/requests/{request}/approve"),
            None,
        )
        .await?;
    let job = studio
        .compute
        .workload(&namespace, &copy)
        .await?
        .ok_or("no copy job")?;
    let copying = review(&studio, &admin).await?;
    studio
        .compute
        .finish(&namespace, &copy, WorkloadPhase::Succeeded, "copied");
    let copied = review(&studio, &admin).await?;
    let withheld_before = studio.engines.withheld("qwen-tutor-v1").await?;
    studio.shared.serve(Tier::Researcher, "qwen-tutor-v1")?;
    let published = review(&studio, &admin).await?;

    assert_eq!(waiting[0]["state"], json!("waiting"));
    assert_eq!(waiting[0]["serve"], json!(null));
    expect(&early_unpublish, StatusCode::CONFLICT)?;
    expect(&approved, StatusCode::NO_CONTENT)?;
    assert_eq!(
        job.spec.pinned_node.map(|node| node.to_string()),
        Some("worker-1".to_owned())
    );
    assert_eq!(
        job.spec.env.get("MODEL_FOLDER").map(String::as_str),
        Some("qwen-tutor-v1")
    );
    assert!(
        job.spec
            .volumes
            .iter()
            .any(|volume| volume.mount_path == "/source" && volume.read_only)
    );
    assert!(
        job.spec
            .volumes
            .iter()
            .any(|volume| volume.claim.to_string() == "finetune-models" && !volume.read_only)
    );
    assert_eq!(copying[0]["state"], json!("copying"));
    assert_eq!(copied[0]["state"], json!("approved"));
    assert_eq!(
        copied[0]["serve"],
        json!({
            "tier": "researcher",
            "model_url": "/data/models/qwen-tutor-v1",
            "served_name": "qwen-tutor-v1"
        })
    );
    assert!(!withheld_before);
    assert_eq!(published[0]["state"], json!("published"));
    Ok(())
}

async fn published(studio: &Studio, admin: &Person, request: &str) -> TestResult {
    let namespace = Namespace::new(NAMESPACE)?;
    let copy = WorkloadName::new(format!("model-copy-{}", Uuid::parse_str(request)?.simple()))?;
    expect(
        &studio
            .send(
                admin,
                Method::POST,
                &format!("/requests/{request}/approve"),
                None,
            )
            .await?,
        StatusCode::NO_CONTENT,
    )?;
    studio
        .compute
        .finish(&namespace, &copy, WorkloadPhase::Succeeded, "copied");
    review(studio, admin).await?;
    studio.shared.serve(Tier::Researcher, "qwen-tutor-v1")?;
    review(studio, admin).await?;
    Ok(())
}

#[tokio::test]
async fn unpublishing_withholds_a_shared_model_at_once_and_is_recorded() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let admin = studio.admin().await?;
    let model = studio.uploaded(&owner, "Qwen tutor").await?;
    let request = asked(
        &studio,
        &owner,
        &model,
        &card("Qwen Tutor v1", "researchers"),
    )
    .await?;
    published(&studio, &admin, &request).await?;

    let unpublished = studio
        .send(
            &admin,
            Method::POST,
            &format!("/requests/{request}/unpublish"),
            Some(&json!({ "note": "The licence does not allow sharing." })),
        )
        .await?;
    let detail = studio.detail(&owner, &model).await?;

    expect(&unpublished, StatusCode::NO_CONTENT)?;
    assert!(studio.engines.withheld("qwen-tutor-v1").await?);
    assert_eq!(detail["request"]["state"], json!("unpublished"));
    let actions: Vec<&str> = detail["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["action"].as_str())
                .collect()
        })
        .unwrap_or_default();
    for action in [
        "requested",
        "approved",
        "copied",
        "published",
        "unpublished",
    ] {
        assert!(
            actions.contains(&action),
            "{action} missing from {actions:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_declined_request_closes_with_a_note_and_a_failed_copy_waits_again() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let admin = studio.admin().await?;
    let model = studio.uploaded(&owner, "Qwen tutor").await?;
    let request = asked(&studio, &owner, &model, &card("Qwen Tutor", "researchers")).await?;
    let namespace = Namespace::new(NAMESPACE)?;
    let copy = WorkloadName::new(format!(
        "model-copy-{}",
        Uuid::parse_str(&request)?.simple()
    ))?;

    expect(
        &studio
            .send(
                &admin,
                Method::POST,
                &format!("/requests/{request}/approve"),
                None,
            )
            .await?,
        StatusCode::NO_CONTENT,
    )?;
    studio.compute.finish(
        &namespace,
        &copy,
        WorkloadPhase::Failed("disk full".to_owned()),
        "",
    );
    let failed = review(&studio, &admin).await?;
    let silent = studio
        .send(
            &admin,
            Method::POST,
            &format!("/requests/{request}/decline"),
            Some(&json!({ "note": " " })),
        )
        .await?;
    let declined = studio
        .send(
            &admin,
            Method::POST,
            &format!("/requests/{request}/decline"),
            Some(&json!({ "note": "Please add the evaluation results to the card." })),
        )
        .await?;
    let after = review(&studio, &admin).await?;
    let again = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/requests"),
            Some(&card("Qwen Tutor", "researchers")),
        )
        .await?;

    assert_eq!(failed[0]["state"], json!("waiting"));
    assert!(
        failed[0]["problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("disk full"))
    );
    expect(&silent, StatusCode::UNPROCESSABLE_ENTITY)?;
    expect(&declined, StatusCode::NO_CONTENT)?;
    assert_eq!(after.len(), 0);
    expect(&again, StatusCode::CREATED)?;
    Ok(())
}

#[tokio::test]
async fn students_get_a_model_only_when_the_policy_allows_and_a_target_exists() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let model = studio.uploaded(&owner, "Qwen tutor").await?;

    let switched_off = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/requests"),
            Some(&card("Qwen Tutor", "everyone")),
        )
        .await?;
    studio
        .state
        .features
        .set(&STUDENT_PUBLISHING, &json!(true))?;
    let not_set_up = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/requests"),
            Some(&card("Qwen Tutor", "everyone")),
        )
        .await?;
    studio.shared.serve(Tier::Researcher, "qwen-tutor")?;
    let taken = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/requests"),
            Some(&card("Qwen Tutor", "researchers")),
        )
        .await?;
    let withdrawn = {
        let request = asked(
            &studio,
            &owner,
            &model,
            &card("Qwen Tutor 2", "researchers"),
        )
        .await?;
        studio
            .send(
                &owner,
                Method::POST,
                &format!("/requests/{request}/withdraw"),
                None,
            )
            .await?
    };

    expect(&switched_off, StatusCode::FORBIDDEN)?;
    expect(&not_set_up, StatusCode::CONFLICT)?;
    expect(&taken, StatusCode::CONFLICT)?;
    expect(&withdrawn, StatusCode::NO_CONTENT)?;
    Ok(())
}

#[tokio::test]
async fn an_administrator_may_offer_their_own_model_to_students_with_the_switch_off() -> TestResult
{
    let studio = studio().await?;
    let admin = studio.admin().await?;
    let model = studio.uploaded(&admin, "Qwen tutor").await?;

    let list = studio.send(&admin, Method::GET, "/models", None).await?;
    let offered = studio
        .send(
            &admin,
            Method::POST,
            &format!("/models/{model}/requests"),
            Some(&card("Qwen Tutor", "everyone")),
        )
        .await?;

    expect(&list, StatusCode::OK)?;
    assert_eq!(list.body["student_publishing"], true);
    expect(&offered, StatusCode::CONFLICT)?;
    assert!(
        text(&offered.body["message"])?.contains("not set up"),
        "{}",
        offered.body
    );
    Ok(())
}
