use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::{WorkloadKind, WorkloadPhase};
use time::Duration;
use uuid::Uuid;

use crate::support::{NAMESPACE, TestResult, expect, studio, text};

fn workload_of(engine: &str) -> Result<WorkloadName, Box<dyn std::error::Error>> {
    Ok(WorkloadName::new(format!(
        "private-model-{}",
        Uuid::parse_str(engine)?.simple()
    ))?)
}

#[tokio::test]
async fn a_private_engine_runs_on_the_booked_slice_until_the_booking_ends() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let model = studio.uploaded(&owner, "Qwen tutor").await?;
    let booking = studio.book(&owner, 40)?;
    let namespace = Namespace::new(NAMESPACE)?;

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
    let name = workload_of(&engine)?;
    let workload = studio
        .compute
        .workload(&namespace, &name)
        .await?
        .ok_or("the engine was not created")?;
    let again = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/engine"),
            Some(&json!({ "booking": booking })),
        )
        .await?;

    assert_eq!(studio.bookings.closed(), [booking]);
    assert_eq!(workload.spec.kind, WorkloadKind::Session);
    assert_eq!(
        workload.spec.pinned_node.as_ref().map(ToString::to_string),
        Some("gpu-node-1".to_owned())
    );
    assert_eq!(
        workload
            .spec
            .gpu
            .as_ref()
            .map(|gpu| gpu.resource.to_string()),
        Some("nvidia.com/mig-3g.40gb".to_owned())
    );
    assert!(
        workload
            .spec
            .command
            .contains(&"private/qwen-tutor".to_owned())
    );
    assert!(workload.spec.env.contains_key("VLLM_API_KEY"));
    assert!(workload.spec.volumes.iter().all(|volume| volume.read_only));
    assert_eq!(
        workload
            .spec
            .volumes
            .first()
            .and_then(|volume| volume.sub_path.clone()),
        Some(format!(
            "{}/{}",
            owner.id.simple(),
            Uuid::parse_str(&model)?.simple()
        ))
    );
    expect(&again, StatusCode::CONFLICT)?;

    studio
        .compute
        .set_phase(&namespace, &name, WorkloadPhase::Running);
    studio.compute.set_address(&namespace, &name, "10.42.0.9");
    let running = studio.detail(&owner, &model).await?;
    studio.clock.advance(Duration::hours(3));
    let ended = studio.detail(&owner, &model).await?;
    let after = studio
        .engines
        .engine(owner.id, "private/qwen-tutor", studio.now())
        .await?;

    assert_eq!(running["engine"]["state"], json!("running"));
    assert_eq!(ended["engine"], json!(null));
    assert!(after.is_none());
    assert!(
        studio
            .compute
            .deletions()
            .iter()
            .any(|deletion| deletion.name == name)
    );
    Ok(())
}

#[tokio::test]
async fn an_engine_needs_a_booking_the_researcher_holds_now_with_enough_memory() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let other = studio.researcher().await?;
    let model = studio.uploaded(&owner, "Qwen tutor").await?;
    let someone_elses = studio.book(&other, 40)?;
    let too_small = studio.book(&owner, 1)?;

    let borrowed = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/engine"),
            Some(&json!({ "booking": someone_elses })),
        )
        .await?;
    let cramped = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/engine"),
            Some(&json!({ "booking": too_small })),
        )
        .await?;

    expect(&borrowed, StatusCode::CONFLICT)?;
    expect(&cramped, StatusCode::CONFLICT)?;
    assert_eq!(studio.bookings.closed(), Vec::<Uuid>::new());
    Ok(())
}

#[tokio::test]
async fn stopping_an_engine_removes_it_from_the_cluster() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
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
    let engine = text(&started.body["id"])?;
    let name = workload_of(&engine)?;

    let stopped = studio
        .send(
            &owner,
            Method::POST,
            &format!("/engines/{engine}/stop"),
            None,
        )
        .await?;
    let detail = studio.detail(&owner, &model).await?;

    expect(&stopped, StatusCode::NO_CONTENT)?;
    assert_eq!(detail["engine"], json!(null));
    assert!(
        studio
            .compute
            .deletions()
            .iter()
            .any(|deletion| deletion.name == name)
    );
    Ok(())
}
