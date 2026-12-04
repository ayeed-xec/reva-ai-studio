use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_compute::finetune::SessionPod;
use studio_compute::workload::WorkloadPhase;

use crate::support::{AIDAPTIV_CONFIG, LARGE_MODEL, Lab, TestResult, lab_with};

fn aidaptiv_run(template: &str) -> Value {
    json!({
        "name": "llama-8b-full",
        "engine": "aidaptiv",
        "template": template,
        "base_model": LARGE_MODEL,
        "dataset": "faculty/qa-pairs.jsonl",
        "lora_rank": 16,
        "epochs": 2,
        "data": { "strategy": "qa", "question_key": "prompt", "answer_key": "response" },
    })
}

fn session(user: &str, slot: &str) -> SessionPod {
    SessionPod {
        name: format!("aidaptiv-{user}"),
        claims: vec![format!("finetune-home-{user}"), slot.to_owned()],
        finished: false,
        stopping: false,
    }
}

fn job_of(lab: &Lab) -> Result<(String, String), Box<dyn std::error::Error>> {
    lab.space
        .started()
        .into_iter()
        .rev()
        .find(|(name, _)| name.starts_with("aidaptiv-job-"))
        .ok_or_else(|| "no aiDAPTIV job was started".into())
}

async fn slot_of(lab: &Lab, run: &str) -> Result<Option<String>, Box<dyn std::error::Error>> {
    Ok(
        sqlx::query_scalar("SELECT offload_claim FROM finetune_runs WHERE id = $1::uuid")
            .bind(run)
            .fetch_one(lab.pool())
            .await?,
    )
}

#[tokio::test]
async fn a_researcher_starts_an_aidaptiv_run_on_a_free_ssd_slot() -> TestResult {
    let lab = lab_with(AIDAPTIV_CONFIG).await?;
    let priya = lab.researcher().await?;
    lab.space
        .add_pod(session("ravi", "finetune-offload-slot-1"));

    let run = lab.started(&priya, &aidaptiv_run("full")).await?;

    let (name, manifest) = job_of(&lab)?;
    assert_eq!(name, format!("aidaptiv-job-{}", run.replace('-', "")));
    let job: Value = serde_json::from_str(&manifest)?;
    assert_eq!(
        job["spec"]["template"]["spec"]["volumes"][0]["persistentVolumeClaim"]["claimName"],
        "finetune-offload-slot-2"
    );
    assert_eq!(
        slot_of(&lab, &run).await?.as_deref(),
        Some("finetune-offload-slot-2")
    );
    let detail = lab.detail(&priya, &run).await?;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.body["engine"], "aidaptiv");
    assert_eq!(detail.body["state"], "starting");
    Ok(())
}

#[tokio::test]
async fn sessions_and_jobs_together_never_take_more_than_the_four_slots() -> TestResult {
    let lab = lab_with(AIDAPTIV_CONFIG).await?;
    let priya = lab.researcher().await?;
    for (user, slot) in [
        ("ravi", "finetune-offload-slot-1"),
        ("kiran", "finetune-offload-slot-3"),
    ] {
        lab.space.add_pod(session(user, slot));
    }

    let first = lab.started(&priya, &aidaptiv_run("lora")).await?;
    let second = lab.started(&priya, &aidaptiv_run("lora")).await?;
    let refused = lab.start(&priya, &aidaptiv_run("lora")).await?;

    assert_eq!(
        slot_of(&lab, &first).await?.as_deref(),
        Some("finetune-offload-slot-2")
    );
    assert_eq!(
        slot_of(&lab, &second).await?.as_deref(),
        Some("finetune-offload-slot-4")
    );
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.body["code"], "aidaptiv_full");
    assert_eq!(lab.run_count().await?, 2);
    Ok(())
}

#[tokio::test]
async fn the_slot_comes_back_when_a_run_finishes_fails_or_is_stopped() -> TestResult {
    let lab = lab_with(AIDAPTIV_CONFIG).await?;
    let priya = lab.researcher().await?;
    for (user, slot) in [
        ("ravi", "finetune-offload-slot-1"),
        ("kiran", "finetune-offload-slot-2"),
        ("asha", "finetune-offload-slot-3"),
    ] {
        lab.space.add_pod(session(user, slot));
    }

    let finishing = lab.started(&priya, &aidaptiv_run("lora")).await?;
    let (job, _) = job_of(&lab)?;
    lab.space.set_job_phase(&job, WorkloadPhase::Running);
    lab.space.set_log(
        &job,
        "reva: pinned to GPU share MIG-1\nstep 30 | loss 1.25\n",
    );
    let running = lab.detail(&priya, &finishing).await?;
    assert_eq!(running.body["state"], "running");
    let metrics = running.body["metrics"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        metrics
            .iter()
            .any(|sample| sample["metric"] == "training_loss" && sample["value"] == 1.25)
    );
    assert!(
        metrics
            .iter()
            .any(|sample| sample["metric"] == "training_step" && sample["value"] == 30.0)
    );

    lab.space.set_job_phase(&job, WorkloadPhase::Succeeded);
    let finished = lab.detail(&priya, &finishing).await?;
    assert_eq!(finished.body["state"], "succeeded");
    assert_eq!(finished.body["artefacts"][0]["kind"], "adapter");

    let failing = lab.started(&priya, &aidaptiv_run("full")).await?;
    let (job, _) = job_of(&lab)?;
    lab.space.set_log(&job, "reva: the dataset /data/datasets/faculty/qa-pairs.jsonl is not in the shared datasets folder; copy it there and start the run again\n");
    lab.space
        .set_job_phase(&job, WorkloadPhase::Failed("the job failed".to_owned()));
    let failed = lab.detail(&priya, &failing).await?;
    assert_eq!(failed.body["state"], "failed");
    assert!(
        failed.body["outcome"]
            .as_str()
            .is_some_and(|outcome| outcome.contains("not in the shared datasets folder"))
    );

    let stopping = lab.started(&priya, &aidaptiv_run("lora")).await?;
    let (job, _) = job_of(&lab)?;
    let stopped = lab
        .send(
            &priya,
            Method::POST,
            &format!("/runs/{stopping}/stop"),
            None,
        )
        .await?;
    assert_eq!(stopped.status, StatusCode::NO_CONTENT);
    assert!(lab.space.stopped().contains(&job));

    let again = lab.started(&priya, &aidaptiv_run("lora")).await?;
    assert_eq!(
        slot_of(&lab, &again).await?.as_deref(),
        Some("finetune-offload-slot-4")
    );
    Ok(())
}

#[tokio::test]
async fn students_keep_the_standard_engine() -> TestResult {
    let lab = lab_with(AIDAPTIV_CONFIG).await?;
    let asha = lab.student().await?;

    let refused = lab.start(&asha, &aidaptiv_run("lora")).await?;

    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.body["code"], "aidaptiv_researchers_only");
    assert_eq!(lab.space.started().len(), 0);
    Ok(())
}

#[tokio::test]
async fn refuses_unsafe_or_unsupported_requests_before_touching_the_cluster() -> TestResult {
    let lab = lab_with(AIDAPTIV_CONFIG).await?;
    let priya = lab.researcher().await?;
    let mut qlora = aidaptiv_run("qlora");
    qlora["template"] = json!("qlora");
    let mut injected = aidaptiv_run("lora");
    injected["data"]["user_prompt"] = json!("{question}\nnum_gpus: {gpus}");
    let mut escaped = aidaptiv_run("lora");
    escaped["dataset"] = json!("../../etc/passwd");
    let mut free_form = aidaptiv_run("lora");
    free_form["data"]["yaml"] = json!("num_gpus: 8");

    for request in [qlora, injected, escaped, free_form] {
        let answer = lab.start(&priya, &request).await?;
        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{request}");
    }
    let full_standard = lab
        .start(
            &priya,
            &json!({
                "name": "x", "template": "full", "base_model": LARGE_MODEL,
                "dataset": "faculty/qa", "lora_rank": 16, "epochs": 1,
            }),
        )
        .await?;
    assert_eq!(full_standard.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(lab.space.started().len(), 0);
    assert_eq!(lab.run_count().await?, 0);
    Ok(())
}

#[tokio::test]
async fn an_admin_can_render_the_job_without_starting_it() -> TestResult {
    let lab = lab_with(AIDAPTIV_CONFIG).await?;
    let admin = lab.admin().await?;
    let priya = lab.researcher().await?;

    let rendered = lab
        .send(
            &admin,
            Method::POST,
            "/aidaptiv/dry-run",
            Some(&aidaptiv_run("full")),
        )
        .await?;
    let refused = lab
        .send(
            &priya,
            Method::POST,
            "/aidaptiv/dry-run",
            Some(&aidaptiv_run("full")),
        )
        .await?;

    assert_eq!(rendered.status, StatusCode::OK);
    assert_eq!(rendered.body["offload_claim"], "finetune-offload-slot-1");
    assert_eq!(rendered.body["job"]["kind"], "Job");
    assert!(
        rendered.body["files"]["dataset"]
            .as_str()
            .is_some_and(|dataset| dataset.contains("question_key: \"prompt\""))
    );
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(lab.space.started().len(), 0);
    assert_eq!(lab.run_count().await?, 0);
    Ok(())
}

#[tokio::test]
async fn research_options_offer_aidaptiv_with_free_slots_and_memory_estimates() -> TestResult {
    let lab = lab_with(AIDAPTIV_CONFIG).await?;
    let priya = lab.researcher().await?;
    lab.space
        .add_pod(session("ravi", "finetune-offload-slot-1"));

    let options = lab.send(&priya, Method::GET, "/run-options", None).await?;

    assert_eq!(options.body["aidaptiv"]["free_slots"], 3);
    assert_eq!(options.body["aidaptiv"]["total_slots"], 4);
    assert_eq!(options.body["aidaptiv"]["slice_memory_gib"], 48);
    assert_eq!(
        options.body["aidaptiv"]["templates"],
        json!(["lora", "full"])
    );
    let large = options.body["models"]
        .as_array()
        .and_then(|models| models.iter().find(|model| model["id"] == LARGE_MODEL))
        .cloned()
        .ok_or("no large model")?;
    assert!(large["full_gib"].as_u64() > Some(48));

    let plain = crate::support::lab().await?;
    let ravi = plain.researcher().await?;
    let options = plain.send(&ravi, Method::GET, "/run-options", None).await?;
    assert_eq!(options.body["aidaptiv"], Value::Null);
    let refused = plain.start(&ravi, &aidaptiv_run("lora")).await?;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.body["code"], "aidaptiv_off");
    Ok(())
}
