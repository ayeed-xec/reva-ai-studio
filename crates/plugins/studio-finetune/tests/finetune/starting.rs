use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_compute::labels::Labels;
use studio_compute::names::Namespace;
use studio_compute::provider::{ComputeError, ComputeProvider};
use studio_finetune::booking::BookingId;
use time::Duration;
use uuid::Uuid;

use crate::support::{
    CONFIG, LARGE_MODEL, Lab, NAMESPACE, SMALL_MODEL, STUDENT_MODEL, Slice, TestResult, lab,
    lab_with, run_request,
};

async fn workloads(lab: &Lab) -> Result<usize, Box<dyn std::error::Error>> {
    Ok(lab
        .compute
        .list_workloads(&Namespace::new(NAMESPACE)?, &Labels::new())
        .await?
        .len())
}

async fn assert_nothing_started(lab: &Lab) -> TestResult {
    assert_eq!(workloads(lab).await?, 0);
    assert_eq!(lab.run_count().await?, 0);
    Ok(())
}

fn code(body: &Value) -> &str {
    body["code"].as_str().unwrap_or_default()
}

fn message(body: &Value) -> &str {
    body["message"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn refuses_a_run_without_a_booking() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let unknown = BookingId::from_uuid(Uuid::now_v7());

    let answer = lab
        .start(&researcher, &run_request(unknown, "lora", SMALL_MODEL))
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(code(&answer.body), "outside_booking");
    assert!(message(&answer.body).contains("book a GPU first"));
    assert_nothing_started(&lab).await
}

#[tokio::test]
async fn refuses_a_run_on_another_persons_booking() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let other = lab.researcher().await?;
    let booking = lab.book_now(&holder, Slice::Share)?;

    let answer = lab
        .start(&other, &run_request(booking, "lora", SMALL_MODEL))
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(code(&answer.body), "outside_booking");
    assert_nothing_started(&lab).await
}

#[tokio::test]
async fn refuses_a_run_before_the_booking_starts() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let booking = lab.book(
        &researcher,
        Slice::Share,
        Duration::hours(5),
        Duration::hours(7),
    )?;

    let answer = lab
        .start(&researcher, &run_request(booking, "qlora", SMALL_MODEL))
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(
        message(&answer.body),
        "Your booking on S3 starts at 14:00 UTC on 2026-12-01. Start the run once the booking has begun."
    );
    assert_nothing_started(&lab).await
}

#[tokio::test]
async fn refuses_a_run_after_the_booking_ends() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let booking = lab.book(
        &researcher,
        Slice::Share,
        Duration::hours(-2),
        Duration::hours(-1),
    )?;

    let answer = lab
        .start(&researcher, &run_request(booking, "lora", SMALL_MODEL))
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert!(message(&answer.body).contains("ended at 08:00 UTC on 2026-12-01"));
    assert_nothing_started(&lab).await
}

#[tokio::test]
async fn a_training_job_cannot_run_past_its_booking() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let booking = lab.book(
        &researcher,
        Slice::Share,
        Duration::minutes(-50),
        Duration::minutes(10),
    )?;

    let run = lab
        .started(&researcher, &run_request(booking, "lora", SMALL_MODEL))
        .await?;

    let workload = lab
        .compute
        .list_workloads(&Namespace::new(NAMESPACE)?, &Labels::new())
        .await?
        .pop()
        .ok_or("no workload was created")?;
    assert_eq!(
        workload.spec.deadline,
        Some(std::time::Duration::from_secs(10 * 60 + 120))
    );
    let detail = lab.detail(&researcher, &run).await?;
    assert_eq!(
        detail.body["job_spec"]["spec"]["activeDeadlineSeconds"],
        json!(10 * 60 + 120)
    );
    Ok(())
}

#[tokio::test]
async fn lets_a_researcher_fine_tune_a_large_model_on_a_whole_gpu() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let booking = lab.book_now(&researcher, Slice::WholeGpu)?;

    let run = lab
        .started(&researcher, &run_request(booking, "lora", LARGE_MODEL))
        .await?;

    let workload = lab
        .compute
        .list_workloads(&Namespace::new(NAMESPACE)?, &Labels::new())
        .await?
        .pop()
        .ok_or("no workload was created")?;
    let labels: Vec<(String, String)> = workload
        .spec
        .labels
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
    assert_eq!(
        labels,
        [
            (
                "studio.reva.edu.in/booking".to_owned(),
                booking.as_uuid().to_string()
            ),
            ("studio.reva.edu.in/finetune-run".to_owned(), run.clone()),
            (
                "studio.reva.edu.in/user".to_owned(),
                researcher.caller.user().as_uuid().to_string()
            ),
        ]
    );
    assert_eq!(
        workload.spec.gpu.map(|gpu| gpu.resource.to_string()),
        Some("nvidia.com/gpu".to_owned())
    );
    assert_eq!(
        workload.spec.pinned_node.map(|node| node.to_string()),
        Some("gpu-node-a".to_owned())
    );
    assert_eq!(
        workload.spec.command,
        [
            "python",
            "-m",
            "reva_train",
            "--template",
            "lora",
            "--base-model",
            LARGE_MODEL,
            "--dataset",
            "y3/amazon_reviews_polarity",
            "--lora-rank",
            "16",
            "--epochs",
            "3",
            "--output",
            &format!("/artefacts/finetune/{run}"),
        ]
    );
    Ok(())
}

async fn mounts_of(
    lab: &Lab,
    slice: Slice,
    case: &str,
) -> Result<(Value, Value), Box<dyn std::error::Error>> {
    let person = lab.researcher().await?;
    let booking = lab.book_now(&person, slice)?;
    let run = lab
        .started(&person, &run_request(booking, "lora", SMALL_MODEL))
        .await?;
    let spec = lab.detail(&person, &run).await?.body["job_spec"].clone();
    let pod = &spec["spec"]["template"]["spec"];
    let workload = lab
        .compute
        .list_workloads(&Namespace::new(NAMESPACE)?, &Labels::new())
        .await?
        .pop()
        .ok_or("no workload was created")?;
    assert_eq!(
        pod["volumes"].as_array().map(Vec::len),
        Some(workload.spec.volumes.len()),
        "{case}"
    );
    assert_eq!(
        pod["containers"][0]["env"].as_array().map(Vec::len),
        Some(workload.spec.env.len())
    );
    Ok((pod["volumes"].clone(), pod["containers"][0].clone()))
}

#[tokio::test]
async fn a_run_keeps_its_artefacts_on_the_claim_and_reads_models_and_datasets_read_only()
-> TestResult {
    let config = format!(
        "{CONFIG}\nartefact_claim = \"finetune-artefacts\"\ndatasets_claim = \"finetune-datasets\"\nmodels_claim = \"finetune-models\"\n"
    );
    let lab = lab_with(&config).await?;

    let (volumes, container) = mounts_of(&lab, Slice::WholeGpu, "claims").await?;

    assert_eq!(
        volumes,
        json!([
            { "name": "volume-0", "persistentVolumeClaim": { "claimName": "finetune-artefacts", "readOnly": false } },
            { "name": "volume-1", "persistentVolumeClaim": { "claimName": "finetune-datasets", "readOnly": true } },
            { "name": "volume-2", "persistentVolumeClaim": { "claimName": "finetune-models", "readOnly": true } },
        ])
    );
    assert_eq!(
        container["volumeMounts"],
        json!([
            { "name": "volume-0", "mountPath": "/artefacts/finetune", "readOnly": false },
            { "name": "volume-1", "mountPath": "/data/datasets", "readOnly": true },
            { "name": "volume-2", "mountPath": "/data/models", "readOnly": true },
        ])
    );
    assert_eq!(
        container["env"],
        json!([
            { "name": "HF_HUB_CACHE", "value": "/data/models" },
            { "name": "HF_HUB_OFFLINE", "value": "1" },
        ])
    );
    Ok(())
}

#[tokio::test]
async fn only_runs_on_the_data_node_mount_the_node_local_data_claims() -> TestResult {
    let config = format!(
        "{CONFIG}\nartefact_claim = \"finetune-artefacts\"\ndatasets_claim = \"finetune-datasets\"\nmodels_claim = \"finetune-models\"\ndata_node = \"gpu-node-a\"\n"
    );

    let (on_node, _) = mounts_of(&lab_with(&config).await?, Slice::WholeGpu, "data node").await?;
    let (elsewhere, container) =
        mounts_of(&lab_with(&config).await?, Slice::Share, "other node").await?;

    assert_eq!(on_node.as_array().map(Vec::len), Some(3));
    assert_eq!(
        elsewhere,
        json!([
            { "name": "volume-0", "persistentVolumeClaim": { "claimName": "finetune-artefacts", "readOnly": false } },
        ])
    );
    assert_eq!(container["env"], json!([]));
    Ok(())
}

#[tokio::test]
async fn a_run_mounts_nothing_when_no_claim_is_configured() -> TestResult {
    let lab = lab().await?;

    let (volumes, container) = mounts_of(&lab, Slice::WholeGpu, "no claims").await?;

    assert_eq!(volumes, json!([]));
    assert_eq!(container["volumeMounts"], json!([]));
    assert_eq!(container["env"], json!([]));
    Ok(())
}

#[tokio::test]
async fn a_run_the_cluster_refuses_leaves_the_bookings_session_running() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let booking = lab.book_now(&researcher, Slice::WholeGpu)?;
    lab.compute
        .faults()
        .fail_every_call(ComputeError::Unavailable("connection refused".to_owned()));

    let refused = lab
        .start(&researcher, &run_request(booking, "lora", SMALL_MODEL))
        .await?;

    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(lab.bookings.closed_sessions(), []);
    Ok(())
}

#[tokio::test]
async fn a_run_takes_over_the_gpu_from_its_bookings_session() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let other = lab.researcher().await?;
    let booking = lab.book_now(&researcher, Slice::WholeGpu)?;

    let refused = lab
        .start(&other, &run_request(booking, "lora", SMALL_MODEL))
        .await?;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(lab.bookings.closed_sessions(), []);

    lab.started(&researcher, &run_request(booking, "lora", SMALL_MODEL))
        .await?;

    assert_eq!(lab.bookings.closed_sessions(), [booking]);
    assert_eq!(workloads(&lab).await?, 1);
    Ok(())
}

#[tokio::test]
async fn refuses_settings_outside_the_template() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let booking = lab.book_now(&researcher, Slice::Share)?;
    let cases = [
        (
            "lora_rank",
            json!(12),
            "LoRA rank `12` is not valid: choose 4, 8, 16, 32 or 64",
        ),
        (
            "epochs",
            json!(0),
            "number of epochs `0` is not valid: choose 1 to 10 epochs",
        ),
        (
            "dataset",
            json!("../secrets"),
            "dataset `../secrets` is not valid",
        ),
        (
            "base_model",
            json!("gpt-unknown"),
            "gpt-unknown is not in the base model catalogue",
        ),
        ("name", json!("  "), "Give the run a name"),
        (
            "template",
            json!("dora"),
            "The run request could not be read",
        ),
        (
            "template",
            json!("full"),
            "Full fine-tuning runs on the aiDAPTIV engine",
        ),
    ];

    for (field, value, expected) in cases {
        let mut request = run_request(booking, "lora", STUDENT_MODEL);
        request[field] = value;
        let answer = lab.start(&researcher, &request).await?;

        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
        assert!(
            message(&answer.body).contains(expected),
            "{field}: {}",
            answer.body
        );
    }
    assert_nothing_started(&lab).await
}

#[tokio::test]
async fn refuses_a_second_run_while_one_trains_in_the_booking() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let booking = lab.book_now(&researcher, Slice::Share)?;
    lab.started(&researcher, &run_request(booking, "lora", SMALL_MODEL))
        .await?;

    let answer = lab
        .start(&researcher, &run_request(booking, "qlora", STUDENT_MODEL))
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(code(&answer.body), "booking_busy");
    assert_eq!(
        message(&answer.body),
        "headlines-lora-2 is already training in this booking. Stop it or wait for it to finish before starting another run."
    );
    assert_eq!(workloads(&lab).await?, 1);
    assert_eq!(lab.run_count().await?, 1);
    Ok(())
}

#[tokio::test]
async fn starts_nothing_while_the_bookings_cannot_be_read() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let booking = lab.book_now(&researcher, Slice::Share)?;
    lab.bookings
        .fail_every_call("the booking database is not answering");

    let answer = lab
        .start(&researcher, &run_request(booking, "lora", SMALL_MODEL))
        .await?;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        message(&answer.body),
        "Nothing was changed because the GPU bookings could not be read (the booking database is not answering). Try again in a minute."
    );
    assert_nothing_started(&lab).await
}

#[tokio::test]
async fn records_nothing_when_the_cluster_refuses_the_job() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let booking = lab.book_now(&researcher, Slice::Share)?;
    lab.compute
        .faults()
        .fail_next_call(ComputeError::Unavailable("connection refused".to_owned()));

    let answer = lab
        .start(&researcher, &run_request(booking, "lora", SMALL_MODEL))
        .await?;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code(&answer.body), "cluster_unavailable");
    assert_nothing_started(&lab).await
}

#[tokio::test]
async fn offers_a_researcher_their_current_bookings_and_the_whole_catalogue() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;
    let other = lab.researcher().await?;
    lab.book_now(&researcher, Slice::Share)?;
    lab.book_now(&researcher, Slice::WholeGpu)?;
    lab.book_now(&other, Slice::Share)?;
    lab.book(
        &researcher,
        Slice::Share,
        Duration::hours(3),
        Duration::hours(4),
    )?;

    let options = lab
        .send(&researcher, Method::GET, "/run-options", None)
        .await?
        .body;

    let ids = |list: &Value, key: &str| -> Vec<String> {
        let mut ids: Vec<String> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| item[key].as_str().map(str::to_owned))
            .collect();
        ids.sort();
        ids
    };
    assert_eq!(options["scope"], "research");
    assert_eq!(
        ids(&options["models"], "id"),
        [SMALL_MODEL, LARGE_MODEL, STUDENT_MODEL]
    );
    assert_eq!(ids(&options["bookings"], "slice"), ["G1", "S3"]);
    assert_eq!(options["templates"][1]["label"], "QLoRA");
    assert_eq!(options["class"], Value::Null);
    Ok(())
}
