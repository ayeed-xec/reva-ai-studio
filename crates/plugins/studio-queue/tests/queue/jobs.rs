use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_compute::names::{LabelKey, Namespace, WorkloadName};
use studio_compute::workload::WorkloadPhase;
use studio_ports::datasets::{DatasetSlug, MountedDataset};
use studio_ports::roster::PersonId;

use crate::support::{NAMESPACE, TestResult, checkpoint_argument, job, lab};

fn workload_name(id: &str, attempt: u32) -> Result<WorkloadName, Box<dyn std::error::Error>> {
    Ok(WorkloadName::new(format!(
        "experiment-{}-{attempt}",
        id.replace('-', "")
    ))?)
}

#[tokio::test]
async fn queues_a_one_share_job_without_a_booking() -> TestResult {
    let lab = lab(2).await?;
    let researcher = lab.researcher().await?;

    let id = lab
        .submitted(&researcher, &job("resnet-baseline", 1))
        .await?;

    let workloads = lab.workloads().await?;
    assert_eq!(workloads.len(), 1);
    let labels = &workloads[0].spec.labels;
    assert_eq!(
        labels
            .get(&LabelKey::new("kueue.x-k8s.io/queue-name")?)
            .map(ToString::to_string),
        Some("researcher-jobs".to_owned())
    );
    assert_eq!(
        labels
            .get(&LabelKey::new("studio.reva.edu.in/user")?)
            .map(ToString::to_string),
        Some(researcher.caller.user().as_uuid().to_string())
    );
    assert_eq!(
        checkpoint_argument(&workloads[0]),
        Some(
            format!(
                "/checkpoints/{}/resnet-baseline/",
                researcher.caller.user().as_uuid()
            )
            .as_str()
        )
    );
    let shown = lab.job_on_board(&researcher, &id).await?;
    assert_eq!(shown["state"], "waiting");
    assert_eq!(shown["position"], 1);
    assert_eq!(
        shown["waiting_reason"],
        "A GPU share is free, so it should start within a few minutes."
    );
    let spec = &workloads[0].spec;
    assert_eq!(spec.deadline, Some(Duration::from_secs(8 * 3600)));
    assert_eq!(spec.command, ["python", "train.py", "--epochs", "10"]);
    assert_eq!(spec.volumes.len(), 1);
    assert_eq!(spec.volumes[0].claim.as_str(), "researcher-checkpoints");
    assert_eq!(
        spec.volumes[0].mount_path,
        format!("/checkpoints/{}", researcher.caller.user().as_uuid())
    );
    assert_eq!(
        spec.volumes[0].sub_path,
        Some(researcher.caller.user().as_uuid().to_string())
    );
    Ok(())
}

#[tokio::test]
async fn refuses_a_job_larger_than_one_share_without_a_whole_gpu_window() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;

    let answer = lab.post(&researcher, "/jobs", &job("llama-7b", 2)).await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(
        answer.message(),
        "This needs more than one GPU share. Ask for a night or weekend whole-GPU window, or reduce the batch size."
    );
    assert_eq!(lab.workloads().await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn refuses_a_job_when_the_researcher_has_too_little_gpu_time() -> TestResult {
    let lab = lab(2).await?;
    let researcher = lab.researcher().await?;
    lab.bookings.spend_all_but(479);

    let answer = lab.post(&researcher, "/jobs", &job("no-hours", 1)).await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(answer.body["code"], "needs_gpu_time");
    assert_eq!(lab.workloads().await?.len(), 0);
    lab.bookings.spend_all_but(480);
    lab.submitted(&researcher, &job("enough-hours", 1)).await?;
    Ok(())
}

#[tokio::test]
async fn a_stopped_job_resumes_from_its_checkpoint() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;
    let id = lab
        .submitted(&researcher, &job("resnet-baseline", 1))
        .await?;
    let namespace = Namespace::new(NAMESPACE)?;
    let first = workload_name(&id, 1)?;
    lab.compute
        .set_phase(&namespace, &first, WorkloadPhase::Running);
    lab.admit().await?;
    assert_eq!(
        lab.job_on_board(&researcher, &id).await?["state"],
        "running"
    );
    let original = checkpoint_argument(&lab.workloads().await?[0])
        .map(str::to_owned)
        .ok_or("the first attempt has no checkpoint folder")?;

    let stopped = lab
        .post(&researcher, &format!("/jobs/{id}/stop"), &Value::Null)
        .await?;
    assert_eq!(stopped.status, StatusCode::NO_CONTENT);
    let deletions = lab.compute.deletions();
    assert_eq!(deletions.len(), 1);
    assert_eq!(deletions[0].name, first);
    assert_eq!(deletions[0].grace, Duration::from_secs(120));
    assert_eq!(
        lab.job_on_board(&researcher, &id).await?["state"],
        "stopped"
    );

    let resumed = lab
        .post(&researcher, &format!("/jobs/{id}/resume"), &Value::Null)
        .await?;

    assert_eq!(resumed.status, StatusCode::NO_CONTENT);
    let workloads = lab.workloads().await?;
    assert_eq!(workloads.len(), 1);
    assert_eq!(workloads[0].spec.name, workload_name(&id, 2)?);
    assert_eq!(checkpoint_argument(&workloads[0]), Some(original.as_str()));
    let shown = lab.job_on_board(&researcher, &id).await?;
    assert_eq!(shown["state"], "waiting");
    assert_eq!(shown["attempt"], 2);
    assert_eq!(shown["checkpoint_dir"], original.as_str());
    Ok(())
}

#[tokio::test]
async fn a_running_job_cannot_be_resumed_and_a_stopped_one_cannot_be_stopped() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;
    let id = lab
        .submitted(&researcher, &job("resnet-baseline", 1))
        .await?;

    let resumed = lab
        .post(&researcher, &format!("/jobs/{id}/resume"), &Value::Null)
        .await?;
    lab.post(&researcher, &format!("/jobs/{id}/stop"), &Value::Null)
        .await?;
    let stopped_again = lab
        .post(&researcher, &format!("/jobs/{id}/stop"), &Value::Null)
        .await?;

    assert_eq!(resumed.status, StatusCode::CONFLICT);
    assert_eq!(stopped_again.status, StatusCode::CONFLICT);
    Ok(())
}

#[tokio::test]
async fn explains_why_a_job_is_waiting_and_where_it_is_in_the_queue() -> TestResult {
    let lab = lab(4).await?;
    let first = lab.researcher().await?;
    let second = lab.researcher().await?;
    lab.submitted(&first, &job("first-run", 1)).await?;
    lab.clock.advance(time::Duration::minutes(1));

    let id = lab.submitted(&second, &job("second-run", 1)).await?;

    let shown = lab.job_on_board(&second, &id).await?;
    assert_eq!(shown["position"], 2);
    assert_eq!(
        shown["waiting_reason"],
        "1 experiment is ahead of it. All GPU shares are busy with other experiments, fine-tune sessions or research models."
    );
    assert_eq!(lab.workloads().await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_share_held_for_a_due_booking_is_not_given_to_the_queue() -> TestResult {
    let lab = lab(3).await?;
    lab.bookings.set(1);
    let researcher = lab.researcher().await?;

    let id = lab
        .submitted(&researcher, &job("resnet-baseline", 1))
        .await?;

    assert_eq!(lab.workloads().await?.len(), 0);
    let shown = lab.job_on_board(&researcher, &id).await?;
    assert_eq!(shown["state"], "waiting");
    assert_eq!(
        shown["waiting_reason"],
        "All GPU shares are busy with other experiments, fine-tune sessions or research models. 1 GPU share is held for a booked GPU session that is due now."
    );

    lab.bookings.set(0);
    lab.admit().await?;
    let shown = lab.job_on_board(&researcher, &id).await?;

    assert_eq!(lab.workloads().await?.len(), 1);
    assert_eq!(
        shown["waiting_reason"],
        "A GPU share is free, so it should start within a few minutes."
    );
    Ok(())
}

#[tokio::test]
async fn a_job_that_would_still_run_when_the_next_booking_starts_waits() -> TestResult {
    let lab = lab_with_booking(6).await?;
    let researcher = lab.researcher().await?;

    let id = lab
        .submitted(&researcher, &job("eight-hour-run", 1))
        .await?;
    lab.admit().await?;

    let shown = lab.job_on_board(&researcher, &id).await?;
    assert_eq!(shown["state"], "waiting");
    assert!(
        shown["waiting_reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("before the next booked GPU session"))
    );
    assert_eq!(lab.workloads().await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_job_that_ends_before_the_next_booking_starts() -> TestResult {
    let lab = lab_with_booking(6).await?;
    let researcher = lab.researcher().await?;
    let mut short = job("four-hour-run", 1);
    short["max_run_hours"] = json!(4);

    lab.submitted(&researcher, &short).await?;
    lab.admit().await?;

    assert_eq!(lab.workloads().await?.len(), 1);
    Ok(())
}

async fn lab_with_booking(
    hours_ahead: i64,
) -> Result<crate::support::Lab, Box<dyn std::error::Error>> {
    let lab = lab(3).await?;
    let now = lab.now();
    lab.bookings.book(
        now + time::Duration::hours(hours_ahead),
        now + time::Duration::hours(hours_ahead + 4),
    );
    Ok(lab)
}

#[tokio::test]
async fn opening_the_board_only_reads_and_leaves_admission_to_the_background_job() -> TestResult {
    let lab = lab(3).await?;
    lab.bookings.set(1);
    let researcher = lab.researcher().await?;
    let admin = lab.admin().await?;
    let id = lab
        .submitted(&researcher, &job("resnet-baseline", 1))
        .await?;
    lab.bookings.set(0);
    let queued_before = lab.admission_jobs_waiting().await?;

    let shown = lab.job_on_board(&researcher, &id).await?;
    let waiting = lab.send(&admin, Method::GET, "/waiting", None).await?;

    assert_eq!(waiting.status, StatusCode::OK);
    assert_eq!(shown["state"], "waiting");
    assert_eq!(lab.workloads().await?.len(), 0);
    assert_eq!(lab.admission_jobs_waiting().await?, queued_before + 1);

    lab.admit().await?;

    assert_eq!(lab.workloads().await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn held_jobs_are_looked_at_every_minute_without_anyone_opening_the_page() -> TestResult {
    let lab = lab(3).await?;

    assert!(lab.admission_runs_every_minute());
    Ok(())
}

#[tokio::test]
async fn a_second_admission_pass_waits_for_the_one_that_holds_the_lease() -> TestResult {
    let lab = lab(3).await?;
    lab.bookings.set(1);
    let researcher = lab.researcher().await?;
    lab.submitted(&researcher, &job("resnet-baseline", 1))
        .await?;
    lab.bookings.set(0);
    sqlx::query(
        "INSERT INTO queue_admission_lease (name, holder, held_until) VALUES ('admission', $1, $2)",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(lab.now() + time::Duration::minutes(2))
    .execute(lab.pool())
    .await?;

    lab.admit().await?;
    assert_eq!(lab.workloads().await?.len(), 0);

    lab.clock.advance(time::Duration::minutes(3));
    lab.admit().await?;
    assert_eq!(lab.workloads().await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_job_already_given_shares_counts_against_the_next_one() -> TestResult {
    let lab = lab(3).await?;
    let first = lab.researcher().await?;
    let second = lab.researcher().await?;
    lab.submitted(&first, &job("first-run", 1)).await?;
    lab.clock.advance(time::Duration::minutes(1));

    let id = lab.submitted(&second, &job("second-run", 1)).await?;

    assert_eq!(lab.workloads().await?.len(), 1);
    assert_eq!(lab.job_on_board(&second, &id).await?["position"], 1);
    Ok(())
}

#[tokio::test]
async fn the_administrator_sees_every_waiting_job_and_why_it_waits() -> TestResult {
    let lab = lab(4).await?;
    lab.bookings.set(1);
    let researcher = lab.researcher().await?;
    let admin = lab.admin().await?;
    lab.submitted(&researcher, &job("resnet-baseline", 1))
        .await?;

    let answer = lab.send(&admin, Method::GET, "/waiting", None).await?;
    let refused = lab.send(&researcher, Method::GET, "/waiting", None).await?;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(answer.body["free_shares"], 0);
    assert_eq!(answer.body["booked_shares"], 1);
    let waiting = &answer.body["jobs"][0];
    assert_eq!(waiting["name"], "resnet-baseline");
    assert_eq!(waiting["researcher"], "Fixture researcher");
    assert_eq!(waiting["position"], 1);
    assert_eq!(
        waiting["reason"],
        "All GPU shares are busy with other experiments, fine-tune sessions or research models. 1 GPU share is held for a booked GPU session that is due now."
    );
    Ok(())
}

#[tokio::test]
async fn a_job_paused_for_a_booking_says_it_continues_from_its_checkpoint() -> TestResult {
    let lab = lab(3).await?;
    let researcher = lab.researcher().await?;
    let id = lab
        .submitted(&researcher, &job("resnet-baseline", 1))
        .await?;
    let namespace = Namespace::new(NAMESPACE)?;
    let name = workload_name(&id, 1)?;
    lab.compute
        .set_phase(&namespace, &name, WorkloadPhase::Running);
    lab.admit().await?;

    lab.compute
        .set_phase(&namespace, &name, WorkloadPhase::Pending);
    lab.admit().await?;

    let shown = lab.job_on_board(&researcher, &id).await?;
    assert_eq!(shown["state"], "waiting");
    assert!(
        shown["waiting_reason"]
            .as_str()
            .is_some_and(|reason| reason.starts_with("It was paused to make room"))
    );
    Ok(())
}

#[tokio::test]
async fn refuses_an_image_that_is_not_on_the_allowed_list() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;
    let mut request = job("resnet-baseline", 1);
    request["image"] = json!("docker.io/someone/anything:latest");

    let answer = lab.post(&researcher, "/jobs", &request).await?;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(lab.workloads().await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn two_live_jobs_may_not_share_a_checkpoint_folder() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;
    lab.submitted(&researcher, &job("resnet-baseline", 1))
        .await?;

    let answer = lab
        .post(&researcher, "/jobs", &job("resnet-baseline", 1))
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(answer.body["code"], "checkpoint_folder_busy");
    assert_eq!(lab.workloads().await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_person_without_the_queue_cannot_see_the_board() -> TestResult {
    let lab = lab(0).await?;
    let admin = lab.admin().await?;

    let answer = lab.send(&admin, Method::GET, "/board", None).await?;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn a_job_mounts_the_library_datasets_it_asks_for_read_only() -> TestResult {
    let lab = lab(2).await?;
    let researcher = lab.researcher().await?;
    lab.library.share(
        PersonId::from_uuid(researcher.caller.user().as_uuid()),
        MountedDataset {
            slug: DatasetSlug::new("quiz-marks")?,
            folder: "0193a1c4-5b6e-7c00-8d00-0000000000d1/v2".to_owned(),
            version: 2,
        },
    );
    let mut request = job("with-data", 1);
    request["datasets"] = json!(["quiz-marks"]);
    let mut hidden = job("hidden-data", 1);
    hidden["datasets"] = json!(["someone-elses"]);

    lab.submitted(&researcher, &request).await?;
    let refused = lab.post(&researcher, "/jobs", &hidden).await?;

    let workloads = lab.workloads().await?;
    let volumes = &workloads[0].spec.volumes;
    assert_eq!(volumes.len(), 2);
    assert_eq!(volumes[1].claim.as_str(), "studio-datasets");
    assert_eq!(volumes[1].mount_path, "/datasets/quiz-marks");
    assert_eq!(
        volumes[1].sub_path.as_deref(),
        Some("0193a1c4-5b6e-7c00-8d00-0000000000d1/v2")
    );
    assert!(volumes[1].read_only);
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        refused.message().contains("someone-elses"),
        "{}",
        refused.message()
    );
    Ok(())
}

#[tokio::test]
async fn a_job_waits_while_its_dataset_is_copied_to_the_cluster_and_others_go_ahead() -> TestResult
{
    let lab = lab(2).await?;
    lab.bookings.set(2);
    let researcher = lab.researcher().await?;
    let other = lab.researcher().await?;
    let slug = DatasetSlug::new("quiz-marks")?;
    lab.library.share(
        PersonId::from_uuid(researcher.caller.user().as_uuid()),
        MountedDataset {
            slug: slug.clone(),
            folder: "0193a1c4-5b6e-7c00-8d00-0000000000d1/v2".to_owned(),
            version: 2,
        },
    );
    let mut request = job("with-data", 1);
    request["datasets"] = json!(["quiz-marks"]);
    let waiting = lab.submitted(&researcher, &request).await?;
    lab.clock.advance(time::Duration::minutes(1));
    let plain = lab.submitted(&other, &job("plain-run", 1)).await?;
    lab.library.copying(&slug);
    lab.bookings.set(0);

    lab.admit().await?;

    let names = |workloads: Vec<studio_compute::workload::Workload>| {
        workloads
            .into_iter()
            .map(|workload| workload.spec.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(lab.workloads().await?),
        vec![workload_name(&plain, 1)?]
    );
    assert_eq!(
        lab.job_on_board(&researcher, &waiting).await?["state"],
        "waiting"
    );

    let mut again = job("with-data-again", 1);
    again["datasets"] = json!(["quiz-marks"]);
    let refused = lab.post(&researcher, "/jobs", &again).await?;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert!(
        refused
            .message()
            .contains("still being copied to the GPU cluster"),
        "{}",
        refused.message()
    );

    lab.library.copied(&slug);
    lab.admit().await?;

    assert!(names(lab.workloads().await?).contains(&workload_name(&waiting, 1)?));
    Ok(())
}

#[tokio::test]
async fn a_stopped_job_can_be_deleted_but_a_waiting_one_cannot() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;
    let id = lab
        .submitted(&researcher, &job("resnet-baseline", 1))
        .await?;
    let path = format!("/jobs/{id}");

    let waiting = lab.send(&researcher, Method::DELETE, &path, None).await?;
    assert_eq!(waiting.status, StatusCode::CONFLICT);

    lab.post(&researcher, &format!("/jobs/{id}/stop"), &Value::Null)
        .await?;
    let deleted = lab.send(&researcher, Method::DELETE, &path, None).await?;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(lab.board(&researcher).await?["jobs"], json!([]));
    let again = lab.send(&researcher, Method::DELETE, &path, None).await?;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
    Ok(())
}
