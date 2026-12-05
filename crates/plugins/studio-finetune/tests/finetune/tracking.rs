use std::collections::BTreeMap;
use std::time::Duration as StdDuration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_compute::fakes::Deletion;
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::provider::ComputeError;
use studio_compute::workload::WorkloadPhase;
use studio_ports::metrics::{GpuMetric, Point};
use time::Duration;
use uuid::Uuid;

use crate::support::{Lab, NAMESPACE, Person, SMALL_MODEL, Slice, TestResult, lab, run_request};

async fn started_run(lab: &Lab, holder: &Person) -> Result<String, Box<dyn std::error::Error>> {
    let booking = lab.book_now(holder, Slice::Share)?;
    lab.started(holder, &run_request(booking, "lora", SMALL_MODEL))
        .await
}

fn workload(run: &str) -> Result<(Namespace, WorkloadName), Box<dyn std::error::Error>> {
    Ok((
        Namespace::new(NAMESPACE)?,
        WorkloadName::new(format!("finetune-{}", Uuid::parse_str(run)?.simple()))?,
    ))
}

fn set_phase(lab: &Lab, run: &str, phase: WorkloadPhase) -> TestResult {
    let (namespace, name) = workload(run)?;
    assert!(lab.compute.set_phase(&namespace, &name, phase));
    Ok(())
}

fn record_gpu(lab: &Lab, metric: GpuMetric, value: f64) -> TestResult {
    lab.metrics.record_gpu(
        &Slice::Share.device()?,
        metric,
        [Point {
            at: lab.now(),
            value,
        }],
    );
    Ok(())
}

fn kinds(list: &Value, key: &str) -> Vec<String> {
    list.as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item[key].as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn follows_the_job_to_success_and_records_metrics_and_artefacts() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let run = started_run(&lab, &holder).await?;
    set_phase(&lab, &run, WorkloadPhase::Running)?;
    record_gpu(&lab, GpuMetric::MemoryUsed, 21.6e9)?;
    record_gpu(&lab, GpuMetric::Utilisation, 87.0)?;

    let running = lab.detail(&holder, &run).await?.body;
    set_phase(&lab, &run, WorkloadPhase::Succeeded)?;
    lab.clock.advance(Duration::minutes(40));
    let finished = lab.detail(&holder, &run).await?.body;

    assert_eq!(running["state"], "running");
    assert_eq!(
        kinds(&running["metrics"], "metric"),
        ["gpu_memory_used_bytes", "gpu_utilisation_percent"]
    );
    assert_eq!(running["metrics"][1]["value"], 87.0);
    assert_eq!(finished["state"], "succeeded");
    assert_eq!(finished["outcome"], Value::Null);
    assert_eq!(finished["finished_at"], "2026-12-01T09:40:00Z");
    let told = lab.told().await?;
    assert_eq!(
        told.iter()
            .map(|request| (request.topic, request.reference.as_str()))
            .collect::<Vec<_>>(),
        [("finetune.run_finished", run.as_str())]
    );
    assert_eq!(
        told.first().map(|request| request.facts.clone()),
        Some(BTreeMap::from([
            ("run", "LoRA".to_owned()),
            ("result", "finished".to_owned()),
            ("detail", String::new()),
        ]))
    );
    assert_eq!(
        finished["artefacts"],
        json!([
            { "kind": "adapter", "location": format!("/artefacts/finetune/{run}/adapter") },
            { "kind": "checkpoints", "location": format!("/artefacts/finetune/{run}/checkpoints") },
        ])
    );
    Ok(())
}

#[tokio::test]
async fn reports_a_failed_job_with_its_reason() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let run = started_run(&lab, &holder).await?;
    set_phase(
        &lab,
        &run,
        WorkloadPhase::Failed("the container ran out of memory (OOMKilled)".to_owned()),
    )?;

    let detail = lab.detail(&holder, &run).await?.body;

    assert_eq!(detail["state"], "failed");
    assert_eq!(
        detail["outcome"],
        "The training job failed: the container ran out of memory (OOMKilled)"
    );
    assert_eq!(kinds(&detail["artefacts"], "kind"), ["checkpoints"]);
    let told = lab.told().await?;
    assert_eq!(
        told.first()
            .and_then(|request| request.facts.get("result"))
            .map(String::as_str),
        Some("failed")
    );
    Ok(())
}

#[tokio::test]
async fn stops_the_run_when_its_booking_ends() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let run = started_run(&lab, &holder).await?;
    set_phase(&lab, &run, WorkloadPhase::Running)?;
    lab.clock.advance(Duration::minutes(91));

    let list = lab.send(&holder, Method::GET, "/runs", None).await?.body;
    let detail = lab.detail(&holder, &run).await?.body;
    let (namespace, name) = workload(&run)?;

    assert_eq!(list["runs"][0]["state"], "stopped");
    assert_eq!(list["cluster_reachable"], true);
    assert_eq!(
        lab.compute.deletions(),
        [Deletion {
            namespace,
            name,
            grace: StdDuration::from_secs(120),
        }]
    );
    assert_eq!(
        detail["outcome"],
        "Stopped because the booking ended. Checkpoints written so far are kept."
    );
    Ok(())
}

#[tokio::test]
async fn stopping_a_run_removes_its_job_with_time_to_checkpoint() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let run = started_run(&lab, &holder).await?;
    let stop = format!("/runs/{run}/stop");

    let stopped = lab.send(&holder, Method::POST, &stop, None).await?;
    let again = lab.send(&holder, Method::POST, &stop, None).await?;
    let detail = lab.detail(&holder, &run).await?.body;

    assert_eq!(stopped.status, StatusCode::NO_CONTENT);
    assert_eq!(lab.compute.deletions().len(), 1);
    assert_eq!(
        lab.compute
            .deletions()
            .first()
            .map(|deletion| deletion.grace),
        Some(StdDuration::from_secs(120))
    );
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.body["code"], "run_finished");
    assert_eq!(detail["state"], "stopped");
    assert_eq!(kinds(&detail["artefacts"], "kind"), ["checkpoints"]);
    Ok(())
}

#[tokio::test]
async fn shows_the_last_known_state_while_the_cluster_is_unreachable() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let run = started_run(&lab, &holder).await?;
    set_phase(&lab, &run, WorkloadPhase::Succeeded)?;
    lab.compute
        .faults()
        .fail_every_call(ComputeError::Unavailable("connection refused".to_owned()));

    let list = lab.send(&holder, Method::GET, "/runs", None).await?;
    let detail = lab.detail(&holder, &run).await?;

    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.body["cluster_reachable"], false);
    assert_eq!(list.body["runs"][0]["state"], "starting");
    assert_eq!(detail.body["cluster_reachable"], false);
    Ok(())
}

#[tokio::test]
async fn shows_a_person_only_their_own_runs() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let other = lab.researcher().await?;
    let run = started_run(&lab, &holder).await?;

    let detail = lab.detail(&other, &run).await?;
    let stop = lab
        .send(&other, Method::POST, &format!("/runs/{run}/stop"), None)
        .await?;
    let list = lab.send(&other, Method::GET, "/runs", None).await?.body;

    assert_eq!(detail.status, StatusCode::NOT_FOUND);
    assert_eq!(stop.status, StatusCode::NOT_FOUND);
    assert_eq!(list["runs"], json!([]));
    assert_eq!(lab.compute.deletions().len(), 0);
    Ok(())
}

#[tokio::test]
async fn answers_not_found_for_an_id_that_is_not_a_run() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;

    let answer = lab.detail(&holder, "not-a-run").await?;

    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert_eq!(answer.body["code"], "run_not_found");
    Ok(())
}
#[tokio::test]
async fn a_run_that_never_got_a_gpu_fails_after_thirty_minutes() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let run = started_run(&lab, &holder).await?;
    lab.clock.advance(Duration::minutes(29));
    assert_eq!(lab.detail(&holder, &run).await?.body["state"], "starting");

    lab.clock.advance(Duration::minutes(2));
    let detail = lab.detail(&holder, &run).await?.body;

    assert_eq!(detail["state"], "failed");
    assert_eq!(
        detail["outcome"],
        "The run waited 30 minutes for the GPU or a storage folder it needs and never started, so it was stopped. Start it again once the GPU is free."
    );
    assert_eq!(lab.compute.deletions().len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_run_still_waiting_when_the_booking_ends_says_it_never_started() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let run = started_run(&lab, &holder).await?;
    set_phase(&lab, &run, WorkloadPhase::Pending)?;
    lab.clock.advance(Duration::minutes(91));

    let detail = lab.detail(&holder, &run).await?.body;

    assert_eq!(detail["state"], "stopped");
    assert_eq!(
        detail["outcome"],
        "The run never started before the booking ended: the GPU or a storage folder it needs was not available. Nothing was trained; start it again in your next booking."
    );
    Ok(())
}
