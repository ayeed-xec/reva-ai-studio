use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona;
use studio_ports::blobs::{BlobKey, BlobStore};
use studio_ports::roster::PersonId;
use studio_ports::submissions::{Stage, StudentProgress};
use uuid::Uuid;

use crate::support::{Answer, Host, MEASURED_MEMORY_MB, Session, TestResult};

const NOTEBOOK: &[u8] = br#"{"cells": [{"cell_type": "code", "source": "accuracy = 0.97", "metadata": {}, "execution_count": null, "outputs": []}], "metadata": {}, "nbformat": 4, "nbformat_minor": 5}"#;
const CHECKS: &[u8] = b"def check_accuracy(points=2):\n    assert True\n";

fn experiment(title: &str, device: &str, minutes: u32) -> Value {
    json!({
        "title": title,
        "aim": "Fit a classifier on the iris measurements.",
        "instructions": "1. Load the table\n2. Fit\n3. Report accuracy",
        "required_names": ["train_model", "accuracy"],
        "device": device,
        "minutes": minutes,
        "dataset_id": "iris",
        "marks": 10,
        "ai_help": "hints",
    })
}

fn experiments_uri(lab: &str, version: u32) -> String {
    format!("/labs/{lab}/versions/{version}/experiments")
}

async fn add(
    host: &Host,
    session: &Session,
    (lab, version): (&str, u32),
    body: Value,
) -> Result<Answer, Box<dyn std::error::Error>> {
    host.send(
        session,
        Method::POST,
        &experiments_uri(lab, version),
        Some(body),
    )
    .await
}

async fn list(
    host: &Host,
    session: &Session,
    (lab, version): (&str, u32),
) -> Result<Answer, Box<dyn std::error::Error>> {
    host.send(session, Method::GET, &experiments_uri(lab, version), None)
        .await
}

async fn with_private(
    host: &Host,
    session: &Session,
    (lab, version): (&str, u32),
    experiment: &str,
) -> TestResult {
    let base = format!("{}/{experiment}", experiments_uri(lab, version));
    let solution = host
        .upload(session, &format!("{base}/solution"), NOTEBOOK)
        .await?;
    let checks = host
        .upload(session, &format!("{base}/checks"), CHECKS)
        .await?;
    assert_eq!(solution.status, StatusCode::NO_CONTENT, "{}", solution.body);
    assert_eq!(checks.status, StatusCode::NO_CONTENT, "{}", checks.body);
    Ok(())
}

async fn trial(
    host: &Host,
    session: &Session,
    (lab, version): (&str, u32),
) -> Result<Answer, Box<dyn std::error::Error>> {
    let started = host
        .send(
            session,
            Method::POST,
            &format!("/labs/{lab}/versions/{version}/trials"),
            None,
        )
        .await?;
    assert_eq!(started.status, StatusCode::CREATED, "{}", started.body);
    host.run_jobs().await?;
    host.send(
        session,
        Method::GET,
        &format!(
            "/labs/{lab}/versions/{version}/trials/{}",
            started.text("id")
        ),
        None,
    )
    .await
}

#[tokio::test]
async fn a_mentor_adds_edits_reorders_and_removes_experiments_on_a_draft() -> TestResult {
    let host = Host::start().await?;
    let mentor = host.sign_in(Persona::Faculty, "Meera Iyer").await?;
    let lab = host.create_lab(&mentor, "exp-crud").await?;

    let first = add(
        &host,
        &mentor,
        (&lab, 1),
        experiment("Load data", "cpu", 20),
    )
    .await?;
    let second = add(&host, &mentor, (&lab, 1), experiment("Train", "gpu", 40)).await?;
    let third = add(&host, &mentor, (&lab, 1), experiment("Evaluate", "cpu", 15)).await?;
    let edited = host
        .send(
            &mentor,
            Method::PUT,
            &format!("{}/{}", experiments_uri(&lab, 1), second.text("id")),
            Some(json!({ "title": "Train a model", "device": "gpu", "minutes": 45, "ai_help": "off" })),
        )
        .await?;
    let removed = host
        .send(
            &mentor,
            Method::DELETE,
            &format!("{}/{}", experiments_uri(&lab, 1), first.text("id")),
            None,
        )
        .await?;
    let bad = add(
        &host,
        &mentor,
        (&lab, 1),
        json!({ "title": "Bad", "device": "cpu", "minutes": 10, "required_names": ["not a name"] }),
    )
    .await?;
    let listed = list(&host, &mentor, (&lab, 1)).await?;

    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    assert_eq!(first.body["position"], 0);
    assert_eq!(
        first.body["required_names"],
        json!(["train_model", "accuracy"])
    );
    assert_eq!(first.body["ai_help"], "hints");
    assert_eq!(first.body["has_solution"], false);
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["minutes"], 45);
    assert_eq!(edited.body["ai_help"], "off");
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);
    let rows = listed.body["experiments"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let titles: Vec<&str> = rows
        .iter()
        .filter_map(|row| row["title"].as_str())
        .collect();
    assert_eq!(titles, ["Train a model", "Evaluate"]);
    assert_eq!(rows[0]["position"], 0);
    assert_eq!(rows[1]["id"], third.body["id"]);
    assert_eq!(rows[1]["position"], 1);
    Ok(())
}

#[tokio::test]
async fn experiments_of_a_published_version_never_change() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let lab = host.create_lab(&admin, "exp-frozen").await?;
    let added = add(&host, &admin, (&lab, 1), experiment("Load data", "cpu", 20)).await?;
    let published = host
        .send(
            &admin,
            Method::POST,
            &format!("/labs/{lab}/versions/1/assignments"),
            Some(json!({
                "cohort_id": Uuid::now_v7(),
                "class_slot_id": null,
                "opens_at": host.at(0)?,
                "due_at": host.at(7)?,
                "acknowledged_untested": true,
            })),
        )
        .await?;

    let refused = add(&host, &admin, (&lab, 1), experiment("Late", "cpu", 5)).await?;
    let edit = host
        .send(
            &admin,
            Method::PUT,
            &format!("{}/{}", experiments_uri(&lab, 1), added.text("id")),
            Some(experiment("Renamed", "cpu", 20)),
        )
        .await?;
    let id = Uuid::parse_str(&added.text("id"))?;
    let direct = sqlx::query("UPDATE labs_experiments SET title = 'Sneaky' WHERE id = $1")
        .bind(id)
        .execute(host.pool())
        .await;
    let deleted = sqlx::query("DELETE FROM labs_experiments WHERE id = $1")
        .bind(id)
        .execute(host.pool())
        .await;
    let measured = sqlx::query(
        "UPDATE labs_experiments SET measured_seconds = 3, measured_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(host.pool())
    .await;

    assert_eq!(published.status, StatusCode::CREATED, "{}", published.body);
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.text("code"), "version_published");
    assert_eq!(edit.status, StatusCode::CONFLICT);
    assert!(
        direct.is_err(),
        "the database let a published experiment change"
    );
    assert!(
        deleted.is_err(),
        "the database let a published experiment go"
    );
    assert!(
        measured.is_ok(),
        "a trial measurement was refused: {measured:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_mentor_copies_an_earlier_lab_with_its_experiments_and_private_files() -> TestResult {
    let host = Host::start().await?;
    let mentor = host.sign_in(Persona::Faculty, "Meera Iyer").await?;
    let lab = host.create_lab(&mentor, "exp-source").await?;
    let added = add(&host, &mentor, (&lab, 1), experiment("Train", "gpu", 40)).await?;
    with_private(&host, &mentor, (&lab, 1), &added.text("id")).await?;

    let copied = host
        .send(
            &mentor,
            Method::POST,
            &format!("/labs/{lab}/versions/1/copies"),
            Some(json!({ "slug": "exp-copy", "title": "Copied lab" })),
        )
        .await?;
    let copy = copied.text("id");
    let detail = host
        .send(&mentor, Method::GET, &format!("/labs/{copy}"), None)
        .await?;
    let listed = list(&host, &mentor, (&copy, 1)).await?;
    let row = &listed.body["experiments"][0];
    let (status, solution) = host
        .raw(
            &mentor,
            &format!(
                "{}/{}/solution",
                experiments_uri(&copy, 1),
                row["id"].as_str().unwrap_or_default()
            ),
        )
        .await?;

    assert_eq!(copied.status, StatusCode::CREATED, "{}", copied.body);
    assert_ne!(copy, lab);
    assert_eq!(detail.text("title"), "Copied lab");
    assert_eq!(
        detail.body["versions"][0]["files"],
        json!(["checks.py", "notebook.ipynb"])
    );
    assert_eq!(row["title"], "Train");
    assert_eq!(row["has_solution"], true);
    assert_eq!(row["has_checks"], true);
    assert_ne!(row["id"], added.body["id"]);
    assert_eq!(status, StatusCode::OK);
    assert_eq!(solution, NOTEBOOK);
    Ok(())
}

#[tokio::test]
async fn students_never_receive_the_solution_or_the_checks() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let diya = host.sign_in(Persona::Student, "Diya Patel").await?;
    let batch = Uuid::now_v7();
    host.enrol(&diya, batch);
    let lab = host.create_lab(&admin, "exp-private").await?;
    let added = add(&host, &admin, (&lab, 1), experiment("Train", "gpu", 40)).await?;
    with_private(&host, &admin, (&lab, 1), &added.text("id")).await?;
    let tried = trial(&host, &admin, (&lab, 1)).await?;
    assert_eq!(tried.text("state"), "checked", "{}", tried.body);
    let assignment = host.publish(&admin, (&lab, 1), batch, 0).await?;
    assert_eq!(
        assignment.status,
        StatusCode::CREATED,
        "{}",
        assignment.body
    );

    let page = host
        .send(
            &diya,
            Method::GET,
            &format!("/assigned/{}", assignment.text("id")),
            None,
        )
        .await?;
    let mentor_list = list(&host, &diya, (&lab, 1)).await?;
    let private = host
        .raw(
            &diya,
            &format!("{}/{}/solution", experiments_uri(&lab, 1), added.text("id")),
        )
        .await?;

    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert_eq!(page.body["experiments"][0]["title"], "Train");
    assert_eq!(page.body["experiments"][0]["ai_help"], "hints");
    let text = page.body.to_string();
    for hidden in [
        "solution",
        "checks_key",
        "has_checks",
        "lab-experiments",
        "accuracy = 0.97",
        "check_accuracy",
    ] {
        assert!(
            !text.contains(hidden),
            "the student page holds {hidden}: {text}"
        );
    }
    assert_eq!(page.body["files"], json!(["notebook.ipynb"]));
    assert_eq!(mentor_list.status, StatusCode::FORBIDDEN);
    assert_eq!(private.0, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn a_trial_run_measures_each_experiment_and_the_planner_turns_memory_into_seats() -> TestResult
{
    let host = Host::start().await?;
    let mentor = host.sign_in(Persona::Faculty, "Meera Iyer").await?;
    let lab = host.create_lab(&mentor, "exp-trial").await?;
    let gpu = add(&host, &mentor, (&lab, 1), experiment("Train", "gpu", 40)).await?;
    let cpu = add(&host, &mentor, (&lab, 1), experiment("Plot", "cpu", 10)).await?;
    with_private(&host, &mentor, (&lab, 1), &gpu.text("id")).await?;
    with_private(&host, &mentor, (&lab, 1), &cpu.text("id")).await?;

    let before = list(&host, &mentor, (&lab, 1)).await?;
    let tried = trial(&host, &mentor, (&lab, 1)).await?;
    let after = list(&host, &mentor, (&lab, 1)).await?;

    assert_eq!(before.body["readiness"]["trial_passed"], false);
    assert!(
        before.body["readiness"]["warnings"]
            .to_string()
            .contains("has not been measured")
    );
    assert_eq!(tried.text("state"), "checked", "{}", tried.body);
    assert_eq!(tried.body["experiments"][0]["title"], "Train");
    assert_eq!(
        tried.body["experiments"][0]["peak_memory_mb"],
        MEASURED_MEMORY_MB
    );
    assert_eq!(tried.body["experiments"][1]["outcome"], "checked");
    let train = &after.body["experiments"][0];
    assert_eq!(train["measured"]["seconds"], 0);
    assert_eq!(train["measured"]["memory_mb"], MEASURED_MEMORY_MB);
    assert_eq!(train["planning"]["slots_per_student"], 2);
    assert_eq!(train["planning"]["seats"], 16);
    assert_eq!(train["planning"]["memory_too_high"], false);
    assert!(after.body["experiments"][1]["planning"].is_null());
    assert_eq!(after.body["readiness"]["trial_passed"], true);
    assert_eq!(after.body["readiness"]["seats"], 16);
    assert_eq!(after.body["readiness"]["warnings"], json!([]));
    Ok(())
}

#[tokio::test]
async fn memory_above_a_share_warns_before_booking_using_the_planner_settings() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let lab = host.create_lab(&admin, "exp-memory").await?;
    let big = add(&host, &admin, (&lab, 1), experiment("Big model", "gpu", 40)).await?;
    let small = add(
        &host,
        &admin,
        (&lab, 1),
        experiment("Small model", "gpu", 20),
    )
    .await?;
    for (id, memory) in [(big.text("id"), 30_000), (small.text("id"), 9_000)] {
        sqlx::query(
            "UPDATE labs_experiments SET measured_seconds = 60, measured_memory_mb = $2, measured_at = now() WHERE id = $1",
        )
        .bind(Uuid::parse_str(&id)?)
        .bind(memory)
        .execute(host.pool())
        .await?;
    }

    let warned = list(&host, &admin, (&lab, 1)).await?;
    sqlx::query(
        "INSERT INTO studio_settings (name, value, saved_at, saved_by) VALUES ('planner', $1, now(), $2)",
    )
    .bind(json!({ "labGpus": 1 }))
    .bind(admin.id)
    .execute(host.pool())
    .await?;
    let one_gpu = list(&host, &admin, (&lab, 1)).await?;

    let big_row = &warned.body["experiments"][0];
    assert_eq!(big_row["planning"]["memory_too_high"], true);
    assert_eq!(big_row["planning"]["seats"], 0);
    assert_eq!(big_row["planning"]["memory_with_margin_mb"], 36_000);
    assert!(
        warned.body["readiness"]["warnings"]
            .to_string()
            .contains("Big model needs about 36000 MB")
    );
    assert_eq!(warned.body["readiness"]["seats"], 16);
    assert_eq!(one_gpu.body["experiments"][1]["planning"]["seats"], 8);
    assert_eq!(one_gpu.body["readiness"]["seats"], 8);
    Ok(())
}

#[tokio::test]
async fn a_version_with_experiments_publishes_only_after_a_passing_trial_or_an_acknowledgement()
-> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let lab = host.create_lab(&admin, "exp-gate").await?;
    let added = add(&host, &admin, (&lab, 1), experiment("Train", "gpu", 40)).await?;
    let untried = host.publish(&admin, (&lab, 1), Uuid::now_v7(), 0).await?;
    with_private(&host, &admin, (&lab, 1), &added.text("id")).await?;
    trial(&host, &admin, (&lab, 1)).await?;
    let tried = host.publish(&admin, (&lab, 1), Uuid::now_v7(), 0).await?;

    let other = host.create_lab(&admin, "exp-ack").await?;
    add(&host, &admin, (&other, 1), experiment("Train", "gpu", 40)).await?;
    let acknowledged = host
        .send(
            &admin,
            Method::POST,
            &format!("/labs/{other}/versions/1/assignments"),
            Some(json!({
                "cohort_id": Uuid::now_v7(),
                "class_slot_id": null,
                "opens_at": host.at(0)?,
                "due_at": host.at(7)?,
                "acknowledged_untested": true,
            })),
        )
        .await?;
    let who: Option<Uuid> = sqlx::query_scalar(
        "SELECT untested_acknowledged_by FROM labs_versions WHERE lab_id = $1 AND number = 1",
    )
    .bind(Uuid::parse_str(&other)?)
    .fetch_one(host.pool())
    .await?;

    assert_eq!(untried.status, StatusCode::CONFLICT);
    assert_eq!(untried.text("code"), "trial_required");
    assert_eq!(tried.status, StatusCode::CREATED, "{}", tried.body);
    assert_eq!(
        acknowledged.status,
        StatusCode::CREATED,
        "{}",
        acknowledged.body
    );
    assert_eq!(who, Some(admin.id));
    Ok(())
}

#[tokio::test]
async fn a_correction_after_publishing_keeps_student_work_and_lists_what_changed() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let diya = host.sign_in(Persona::Student, "Diya Patel").await?;
    let batch = Uuid::now_v7();
    host.enrol(&diya, batch);
    let lab = host.create_lab(&admin, "exp-fix").await?;
    let train = add(&host, &admin, (&lab, 1), experiment("Train", "gpu", 40)).await?;
    with_private(&host, &admin, (&lab, 1), &train.text("id")).await?;
    trial(&host, &admin, (&lab, 1)).await?;
    let assignment = host.publish(&admin, (&lab, 1), batch, 0).await?;
    let assignment = assignment.text("id");
    host.submissions.record(StudentProgress {
        assignment: Uuid::parse_str(&assignment)?,
        person: PersonId::from_uuid(diya.id),
        stage: Stage::Graded,
        extended_to: None,
    });
    let before = host
        .send(&diya, Method::GET, &format!("/assigned/{assignment}"), None)
        .await?;

    let started = host
        .send(&admin, Method::POST, &format!("/labs/{lab}/versions"), None)
        .await?;
    let listed = list(&host, &admin, (&lab, 2)).await?;
    let copied = listed.body["experiments"][0]["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    host.send(
        &admin,
        Method::PUT,
        &format!("{}/{copied}", experiments_uri(&lab, 2)),
        Some(experiment("Train", "gpu", 50)),
    )
    .await?;
    let evaluate = add(&host, &admin, (&lab, 2), experiment("Evaluate", "cpu", 10)).await?;
    with_private(&host, &admin, (&lab, 2), &evaluate.text("id")).await?;
    let early = host
        .send(
            &admin,
            Method::POST,
            &format!("/labs/{lab}/versions/2/corrections"),
            Some(json!({ "note": "Longer training time" })),
        )
        .await?;
    trial(&host, &admin, (&lab, 2)).await?;
    let corrected = host
        .send(
            &admin,
            Method::POST,
            &format!("/labs/{lab}/versions/2/corrections"),
            Some(json!({ "note": "Longer training time" })),
        )
        .await?;
    let page = host
        .send(&diya, Method::GET, &format!("/assigned/{assignment}"), None)
        .await?;
    let first = list(&host, &admin, (&lab, 1)).await?;

    assert_eq!(started.status, StatusCode::CREATED, "{}", started.body);
    assert_eq!(early.status, StatusCode::CONFLICT);
    assert_eq!(early.text("code"), "trial_required");
    assert_eq!(corrected.status, StatusCode::CREATED, "{}", corrected.body);
    assert_eq!(corrected.body["from_version"], 1);
    let queued: Vec<(String, bool)> = sqlx::query_as(
        "SELECT payload ->> 'checks_key', (payload ->> 'replaces_checks')::boolean FROM jobs
         WHERE kind = 'grading.set_up_lab' AND payload ->> 'assignment' = $1 ORDER BY created_at",
    )
    .bind(&assignment)
    .fetch_all(host.pool())
    .await?;
    assert_eq!(queued.len(), 2, "{queued:?}");
    assert!(queued[0].0.ends_with("/v1/checks.py") && !queued[0].1);
    assert!(queued[1].0.ends_with("/v2/checks.py") && queued[1].1);
    assert_eq!(corrected.body["moved_assignments"], 1);
    assert_eq!(
        corrected.body["changes"],
        json!([
            { "title": "Train", "change": "changed", "fields": ["minutes"] },
            { "title": "Evaluate", "change": "added", "fields": [] },
        ])
    );
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert_eq!(before.body["lab"]["status"], "graded");
    assert_eq!(page.body["lab"]["assignment_id"], assignment.as_str());
    assert_eq!(page.body["lab"]["status"], "graded");
    let listed = host.send(&diya, Method::GET, "/assigned", None).await?;
    assert_eq!(listed.body["labs"][0]["assignment_id"], assignment.as_str());
    assert_eq!(listed.body["labs"][0]["version"], 2);
    assert_eq!(listed.body["labs"][0]["status"], "graded");
    assert_eq!(page.body["lab"]["version"], 2);
    assert_eq!(page.body["changes"]["note"], "Longer training time");
    assert_eq!(page.body["changes"]["changes"][1]["title"], "Evaluate");
    assert_eq!(page.body["experiments"][0]["minutes"], 50);
    assert_eq!(first.body["experiments"][0]["minutes"], 40);
    Ok(())
}

#[tokio::test]
async fn the_ai_drafts_a_solution_and_checks_that_wait_for_the_mentor() -> TestResult {
    let host = Host::start().await?;
    let mentor = host.sign_in(Persona::Faculty, "Meera Iyer").await?;
    let lab = host.create_lab(&mentor, "exp-draft").await?;
    let added = add(&host, &mentor, (&lab, 1), experiment("Train", "gpu", 40)).await?;
    let draft_uri = format!("{}/{}/draft", experiments_uri(&lab, 1), added.text("id"));

    let drafted = host.send(&mentor, Method::POST, &draft_uri, None).await?;
    let waiting = list(&host, &mentor, (&lab, 1)).await?;
    let review = host.send(&mentor, Method::GET, &draft_uri, None).await?;
    let accepted = host
        .send(
            &mentor,
            Method::PUT,
            &draft_uri,
            Some(json!({ "accept": true })),
        )
        .await?;
    let done = list(&host, &mentor, (&lab, 1)).await?;
    let again = host
        .send(
            &mentor,
            Method::PUT,
            &draft_uri,
            Some(json!({ "accept": true })),
        )
        .await?;
    let row = &done.body["experiments"][0];
    let checks_key = BlobKey::new(format!(
        "lab-experiments/{}/{}/checks.py",
        Uuid::parse_str(&lab)?.simple(),
        Uuid::parse_str(&added.text("id"))?
    ))?;

    assert_eq!(drafted.status, StatusCode::CREATED, "{}", drafted.body);
    assert_eq!(drafted.text("solution"), "accuracy = 0.97\n");
    assert!(drafted.text("checks").starts_with("def check_accuracy"));
    assert_eq!(waiting.body["experiments"][0]["has_draft"], true);
    assert_eq!(waiting.body["experiments"][0]["has_solution"], false);
    assert_eq!(review.text("solution"), "accuracy = 0.97\n");
    assert_eq!(accepted.status, StatusCode::NO_CONTENT);
    assert_eq!(row["has_draft"], false);
    assert_eq!(row["has_solution"], true);
    assert_eq!(row["has_checks"], true);
    assert_eq!(again.status, StatusCode::NOT_FOUND);
    assert!(host.files.get(&checks_key).await.is_ok());
    Ok(())
}

#[tokio::test]
async fn a_teacher_who_is_not_an_author_copies_a_lab_without_its_solution_or_checks() -> TestResult
{
    let host = Host::start().await?;
    let lead = host.sign_in(Persona::Faculty, "Meera Iyer").await?;
    let teacher = host.sign_in(Persona::Faculty, "Kiran Das").await?;
    let lab = host.create_lab(&lead, "exp-guarded").await?;
    let added = add(&host, &lead, (&lab, 1), experiment("Train", "gpu", 40)).await?;
    with_private(&host, &lead, (&lab, 1), &added.text("id")).await?;
    host.upload(
        &lead,
        &format!("/labs/{lab}/versions/1/files/solution.ipynb"),
        NOTEBOOK,
    )
    .await?;
    let joined = host.add_to_team(&lead, &lab, &teacher, "teacher").await?;
    assert!(joined.status.is_success(), "{}", joined.body);

    let copied = host
        .send(
            &teacher,
            Method::POST,
            &format!("/labs/{lab}/versions/1/copies"),
            Some(json!({ "slug": "exp-taken", "title": "Taken lab" })),
        )
        .await?;
    let copy = copied.text("id");
    let listed = list(&host, &teacher, (&copy, 1)).await?;
    let detail = host
        .send(&teacher, Method::GET, &format!("/labs/{copy}"), None)
        .await?;
    let row = &listed.body["experiments"][0];
    let (status, _) = host
        .raw(
            &teacher,
            &format!(
                "{}/{}/solution",
                experiments_uri(&copy, 1),
                row["id"].as_str().unwrap_or_default()
            ),
        )
        .await?;

    assert_eq!(copied.status, StatusCode::CREATED, "{}", copied.body);
    assert_eq!(row["title"], "Train");
    assert_eq!(row["has_solution"], false);
    assert_eq!(row["has_checks"], false);
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        detail.body["versions"][0]["files"],
        json!(["notebook.ipynb"])
    );
    Ok(())
}
