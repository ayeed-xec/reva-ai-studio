use std::error::Error;
use std::io::Read;

use axum::body::to_bytes;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_compute::workload::{Workload, WorkloadPhase};
use studio_ports::datasets::{DatasetError, DatasetLibrary, DatasetSlug};
use studio_ports::roster::PersonId;

use crate::support::{Person, Studio, TestResult, expect, private, shared, studio};

const ROWS: &[u8] = b"name,score\nasha,9\n";

type Copy = (String, String, String, String);

async fn detail(studio: &Studio, person: &Person, id: &str) -> Result<Value, Box<dyn Error>> {
    let answer = studio
        .send(person, Method::GET, &format!("/datasets/{id}"), None)
        .await?;
    expect(&answer, StatusCode::OK)?;
    Ok(answer.body)
}

fn token(job: &Workload) -> Result<String, Box<dyn Error>> {
    job.spec
        .env
        .get("SYNC_TOKEN")
        .cloned()
        .ok_or_else(|| "the copy job has no token".into())
}

fn env<'a>(job: &'a Workload, name: &str) -> Option<&'a str> {
    job.spec.env.get(name).map(String::as_str)
}

fn row(target: &str, path: &str, want: &str, state: &str) -> Copy {
    (
        target.to_owned(),
        path.to_owned(),
        want.to_owned(),
        state.to_owned(),
    )
}

fn reva(name: &str) -> Value {
    let mut details = shared(name);
    details["kind"] = json!("reva");
    details
}

#[tokio::test]
async fn a_new_version_is_ready_for_gpu_jobs_once_its_copy_finishes() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let classmate = studio.student().await?;
    let (id, slug) = studio
        .added(&owner, &[("marks.csv", ROWS)], &shared("Quiz marks"))
        .await?;
    let slug = DatasetSlug::new(slug)?;
    let person = PersonId::from_uuid(owner.id);

    assert_eq!(
        studio.copies().await?,
        [row("cluster", &format!("{id}/v1"), "copy", "pending")]
    );
    assert_eq!(
        studio
            .library
            .attachable(person, std::slice::from_ref(&slug))
            .await,
        Err(DatasetError::NotReady(slug.clone()))
    );
    let waiting = detail(&studio, &owner, &id).await?;
    assert_eq!(waiting["gpu"]["status"], "copying");

    studio.sync().await?;
    let jobs = studio.copy_jobs().await?;
    assert_eq!(jobs.len(), 1);
    assert_eq!(env(&jobs[0], "ACTION"), Some("copy"));
    assert_eq!(env(&jobs[0], "TARGET"), Some(format!("{id}/v1").as_str()));
    assert_eq!(env(&jobs[0], "EXPECT_FILES"), Some("1"));
    assert_eq!(jobs[0].spec.pinned_node, None);
    assert_eq!(jobs[0].spec.volumes[0].claim.as_str(), "studio-datasets");
    assert!(studio.finish_copy(&jobs[0].spec.name, WorkloadPhase::Succeeded));
    studio.sync().await?;

    assert_eq!(studio.copy_jobs().await?, Vec::new());
    assert_eq!(
        studio.copies().await?,
        [row("cluster", &format!("{id}/v1"), "copy", "done")]
    );
    let ready = detail(&studio, &owner, &id).await?;
    assert_eq!(ready["gpu"]["status"], "ready");
    assert_eq!(ready["gpu"]["words"], "Ready for GPU jobs");
    assert_eq!(ready["versions"][0]["gpu"]["words"], "Ready for GPU jobs");
    let mounted = studio.library.attachable(person, &[slug]).await?;
    assert_eq!(mounted[0].folder, format!("{id}/v1"));
    let seen_by_classmate = detail(&studio, &classmate, &id).await?;
    assert_eq!(seen_by_classmate["gpu"], Value::Null);
    let told = studio.told().await?;
    assert_eq!(
        told.iter()
            .map(|request| (
                request.recipient.as_uuid(),
                request.topic,
                request.facts.get("dataset").cloned(),
                request.facts.get("place").cloned(),
            ))
            .collect::<Vec<_>>(),
        [(
            owner.id,
            "datasets.ready",
            Some("Quiz marks".to_owned()),
            Some("GPU jobs".to_owned()),
        )]
    );
    Ok(())
}

#[tokio::test]
async fn a_failed_copy_is_tried_again_and_then_left_for_a_person() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let classmate = studio.student().await?;
    let admin = studio.admin().await?;
    let (id, _) = studio
        .added(&owner, &[("marks.csv", ROWS)], &shared("Quiz marks"))
        .await?;
    studio.sync().await?;
    let first = studio.copy_jobs().await?;
    assert!(studio.finish_copy(
        &first[0].spec.name,
        WorkloadPhase::Failed("the claim is full".to_owned())
    ));
    studio.sync().await?;

    let retrying = detail(&studio, &owner, &id).await?;
    assert_eq!(retrying["gpu"]["status"], "retrying");
    assert_eq!(retrying["gpu"]["reason"], "the claim is full");
    assert_eq!(retrying["can_retry_sync"], false);
    studio.sync().await?;
    assert_eq!(studio.copy_jobs().await?, Vec::new());
    studio.clock.advance(time::Duration::minutes(2));
    studio.sync().await?;
    assert_eq!(studio.copy_jobs().await?.len(), 1);

    sqlx::query("UPDATE datasets_syncs SET attempts = 6")
        .execute(studio.pool())
        .await?;
    studio
        .finish_copies(&WorkloadPhase::Failed("still full".to_owned()))
        .await?;
    studio.sync().await?;
    studio.clock.advance(time::Duration::hours(2));
    studio.sync().await?;
    assert_eq!(studio.copy_jobs().await?, Vec::new());
    let failed = detail(&studio, &owner, &id).await?;
    assert_eq!(failed["gpu"]["status"], "failed");
    assert_eq!(failed["can_retry_sync"], true);
    let seen_by_admin = detail(&studio, &admin, &id).await?;
    assert_eq!(seen_by_admin["gpu"]["reason"], "still full");

    let retry = format!("/datasets/{id}/sync/retry");
    let by_classmate = studio.send(&classmate, Method::POST, &retry, None).await?;
    expect(&by_classmate, StatusCode::FORBIDDEN)?;
    let by_owner = studio.send(&owner, Method::POST, &retry, None).await?;
    expect(&by_owner, StatusCode::NO_CONTENT)?;
    assert_eq!(
        detail(&studio, &owner, &id).await?["gpu"]["status"],
        "copying"
    );
    studio.copied().await?;
    assert_eq!(
        detail(&studio, &owner, &id).await?["gpu"]["status"],
        "ready"
    );
    Ok(())
}

#[tokio::test]
async fn a_copy_job_downloads_only_its_own_version_with_its_token() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    studio
        .added(
            &owner,
            &[("marks.csv", ROWS), ("readme.txt", b"hello")],
            &private("Quiz marks"),
        )
        .await?;
    studio.sync().await?;
    let jobs = studio.copy_jobs().await?;
    let token = token(&jobs[0])?;

    let response = studio.fetch_copy(&owner, &token).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await?;
    let mut archive = tar::Archive::new(bytes.as_ref());
    let mut files = Vec::new();
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.header().entry_type().is_file() {
            let path = entry.path()?.to_string_lossy().into_owned();
            let mut content = Vec::new();
            entry.read_to_end(&mut content)?;
            files.push((path, content));
        }
    }
    files.sort();
    assert_eq!(
        files,
        [
            ("marks.csv".to_owned(), ROWS.to_vec()),
            ("readme.txt".to_owned(), b"hello".to_vec()),
        ]
    );

    let wrong = studio.fetch_copy(&owner, &"0".repeat(64)).await?;
    assert_eq!(wrong.status(), StatusCode::NOT_FOUND);
    let not_hex = studio.fetch_copy(&owner, "../../etc/passwd").await?;
    assert_eq!(not_hex.status(), StatusCode::NOT_FOUND);
    assert!(studio.finish_copy(&jobs[0].spec.name, WorkloadPhase::Succeeded));
    studio.sync().await?;
    let used = studio.fetch_copy(&owner, &token).await?;
    assert_eq!(used.status(), StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn reva_datasets_go_to_aidaptiv_on_the_aidaptiv_node() -> TestResult {
    let studio = studio().await?;
    let faculty = studio.faculty().await?;
    let (id, slug) = studio
        .added(
            &faculty,
            &[("glossary.jsonl", b"{\"term\":\"GPU\"}\n")],
            &reva("Course glossary"),
        )
        .await?;
    let aidaptiv_path = format!("studio/{slug}/v1");

    assert_eq!(
        studio.copies().await?,
        [
            row("aidaptiv", &aidaptiv_path, "copy", "pending"),
            row("cluster", &format!("{id}/v1"), "copy", "pending"),
        ]
    );
    studio.sync().await?;
    let jobs = studio.copy_jobs().await?;
    let to_aidaptiv = jobs
        .iter()
        .find(|job| env(job, "TARGET") == Some(aidaptiv_path.as_str()))
        .ok_or("no copy to aiDAPTIV")?;
    assert_eq!(
        to_aidaptiv
            .spec
            .pinned_node
            .as_ref()
            .map(studio_ports::gpu::NodeName::as_str),
        Some("worker-1")
    );
    assert_eq!(
        to_aidaptiv.spec.volumes[0].claim.as_str(),
        "finetune-datasets"
    );
    studio.finish_copies(&WorkloadPhase::Succeeded).await?;
    studio.sync().await?;
    let ready = detail(&studio, &faculty, &id).await?;
    assert_eq!(ready["aidaptiv"]["status"], "ready");
    assert_eq!(
        ready["aidaptiv"]["path"],
        format!("/data/datasets/{aidaptiv_path}")
    );
    Ok(())
}

#[tokio::test]
async fn only_shared_datasets_can_be_marked_for_aidaptiv_and_unmarking_removes_them() -> TestResult
{
    let studio = studio().await?;
    let researcher = studio.researcher().await?;
    let student = studio.student().await?;
    let (shared_id, slug) = studio
        .added(&researcher, &[("marks.csv", ROWS)], &shared("Quiz marks"))
        .await?;
    let (private_id, _) = studio
        .added(&researcher, &[("notes.csv", ROWS)], &private("My notes"))
        .await?;
    studio.copied().await?;

    let listed = detail(&studio, &researcher, &shared_id).await?;
    assert_eq!(listed["dataset"]["aidaptiv"]["can_mark"], true);
    let private_listed = detail(&studio, &researcher, &private_id).await?;
    assert_eq!(private_listed["dataset"]["aidaptiv"]["can_mark"], false);
    let refused = studio
        .send(
            &researcher,
            Method::PUT,
            &format!("/datasets/{private_id}/aidaptiv"),
            None,
        )
        .await?;
    expect(&refused, StatusCode::CONFLICT)?;
    assert!(
        refused.body["message"]
            .as_str()
            .is_some_and(|message| message.contains("Share this dataset first"))
    );
    let mark = format!("/datasets/{shared_id}/aidaptiv");
    let by_student = studio.send(&student, Method::PUT, &mark, None).await?;
    expect(&by_student, StatusCode::FORBIDDEN)?;

    let marked = studio.send(&researcher, Method::PUT, &mark, None).await?;
    expect(&marked, StatusCode::NO_CONTENT)?;
    let aidaptiv_path = format!("studio/{slug}/v1");
    assert!(
        studio
            .copies()
            .await?
            .contains(&row("aidaptiv", &aidaptiv_path, "copy", "pending"))
    );
    studio.copied().await?;
    let shown = detail(&studio, &researcher, &shared_id).await?;
    assert_eq!(shown["dataset"]["aidaptiv"]["marked"], true);
    assert_eq!(shown["aidaptiv"]["status"], "ready");

    let unmarked = studio
        .send(&researcher, Method::DELETE, &mark, None)
        .await?;
    expect(&unmarked, StatusCode::NO_CONTENT)?;
    assert!(
        studio
            .copies()
            .await?
            .contains(&row("aidaptiv", &aidaptiv_path, "remove", "pending"))
    );
    studio.sync().await?;
    let removal = studio.copy_jobs().await?;
    assert_eq!(removal.len(), 1);
    assert_eq!(env(&removal[0], "ACTION"), Some("remove"));
    assert_eq!(env(&removal[0], "SYNC_TOKEN"), None);
    studio.finish_copies(&WorkloadPhase::Succeeded).await?;
    studio.sync().await?;
    assert!(
        studio
            .copies()
            .await?
            .iter()
            .all(|copy| copy.0 == "cluster")
    );
    Ok(())
}

#[tokio::test]
async fn hiding_a_dataset_takes_it_out_of_aidaptiv() -> TestResult {
    let studio = studio().await?;
    let faculty = studio.faculty().await?;
    let (id, slug) = studio
        .added(
            &faculty,
            &[("glossary.jsonl", b"{}\n")],
            &reva("Course glossary"),
        )
        .await?;
    studio.copied().await?;

    let hidden = studio
        .send(
            &faculty,
            Method::POST,
            &format!("/datasets/{id}/hide"),
            Some(&json!({ "reason": "Under review" })),
        )
        .await?;
    expect(&hidden, StatusCode::NO_CONTENT)?;

    assert_eq!(
        studio.copies().await?,
        [
            row(
                "aidaptiv",
                &format!("studio/{slug}/v1"),
                "remove",
                "pending"
            ),
            row("cluster", &format!("{id}/v1"), "copy", "done"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn deleting_a_dataset_removes_every_copy() -> TestResult {
    let studio = studio().await?;
    let faculty = studio.faculty().await?;
    let (id, slug) = studio
        .added(
            &faculty,
            &[("glossary.jsonl", b"{}\n")],
            &reva("Course glossary"),
        )
        .await?;
    studio.copied().await?;

    let deleted = studio
        .send(&faculty, Method::DELETE, &format!("/datasets/{id}"), None)
        .await?;
    expect(&deleted, StatusCode::NO_CONTENT)?;

    assert_eq!(
        studio.copies().await?,
        [
            row(
                "aidaptiv",
                &format!("studio/{slug}/v1"),
                "remove",
                "pending"
            ),
            row("cluster", &format!("{id}/v1"), "remove", "pending"),
        ]
    );
    studio.sync().await?;
    let removals = studio.copy_jobs().await?;
    assert_eq!(removals.len(), 2);
    assert!(
        removals
            .iter()
            .all(|job| env(job, "ACTION") == Some("remove"))
    );
    studio.finish_copies(&WorkloadPhase::Succeeded).await?;
    studio.sync().await?;
    assert_eq!(studio.copies().await?, Vec::new());
    Ok(())
}
