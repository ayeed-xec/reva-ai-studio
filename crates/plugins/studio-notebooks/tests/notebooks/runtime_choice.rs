use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_plugin::Permission;
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use url::Url;

use crate::support::{BATCH, CHOICE, Failure, Studio, TestResult, YEAR_ONE, studio};

fn hub() -> Result<Option<Url>, url::ParseError> {
    Ok(Some(Url::parse("http://127.0.0.1:9/jupyter/")?))
}

fn enrolled(studio: &Studio) {
    studio.roster.enrol(
        BatchId::from_uuid(BATCH),
        RosterEntry {
            roll_number: "R1".to_owned(),
            display_name: "Asha Rao".to_owned(),
            email: "asha@example.org".to_owned(),
            person: Some(PersonId::from_uuid(studio.student.user().as_uuid())),
        },
    );
}

async fn page(studio: &Studio, lab: uuid::Uuid) -> Result<Value, Failure> {
    let reply = studio
        .call(Method::GET, &format!("/api/notebooks/labs/{lab}"), None)
        .await?;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    Ok(reply.json()?)
}

async fn start_on(
    studio: &Studio,
    lab: uuid::Uuid,
    body: Value,
) -> Result<crate::support::Reply, Failure> {
    studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{lab}/start"),
            Some(&body),
        )
        .await
}

async fn start_on_gpu(studio: &Studio, lab: uuid::Uuid) -> Result<crate::support::Reply, Failure> {
    start_on(studio, lab, json!({ "runtime": "gpu" })).await
}

fn reason(page: &Value, kind: &str) -> Value {
    page["runtime"]["machines"]
        .as_array()
        .and_then(|machines| machines.iter().find(|machine| machine["kind"] == kind))
        .map_or(Value::Null, |machine| machine["closed_because"].clone())
}

#[tokio::test]
async fn a_student_runs_their_own_lab_on_a_class_gpu_share_and_the_minutes_count() -> TestResult {
    let studio = studio(hub()?, true).await?;
    enrolled(&studio);

    let before = page(&studio, CHOICE).await?;
    let started = start_on_gpu(&studio, CHOICE).await?;
    let stopped = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{CHOICE}/stop"),
            None,
        )
        .await?;
    let sessions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notebooks_gpu_sessions WHERE user_id = $1 AND stopped_at IS NOT NULL",
    )
    .bind(studio.student.user().as_uuid())
    .fetch_one(studio.database.db().pool())
    .await?;

    assert_eq!(before["runs_in"], "browser");
    assert_eq!(before["runtime"]["lab_allows"], "either");
    assert_eq!(reason(&before, "gpu"), Value::Null);
    assert_eq!(before["runtime"]["minutes_left"], 30);
    assert_eq!(before["runtime"]["machines"][2]["name"], "GPU mig-3g.48gb");
    assert_eq!(before["runtime"]["machines"][2]["gpu_gb"], 48);
    assert_eq!(before["runtime"]["machines"][2]["free"], true);
    assert_eq!(
        before["runtime"]["machines"][1]["detail"],
        "4 GB memory on a REVA server."
    );
    assert_eq!(started.status, StatusCode::OK, "{}", started.text);
    assert_eq!(started.json()?["runs_in"], "server");
    assert_eq!(
        studio
            .hub
            .running_spec(&studio.hub_user()?)
            .map(|spec| spec.memory_mib.get()),
        None
    );
    assert_eq!(stopped.status, StatusCode::NO_CONTENT);
    assert_eq!(sessions, 1);
    Ok(())
}

#[tokio::test]
async fn the_lab_setting_wins_and_only_students_of_the_lab_may_choose_a_gpu() -> TestResult {
    let studio = studio(hub()?, true).await?;

    let browser_only = page(&studio, YEAR_ONE).await?;
    let not_taking = page(&studio, CHOICE).await?;
    let refused = start_on_gpu(&studio, CHOICE).await?;

    assert_eq!(browser_only["runtime"]["lab_allows"], "browser");
    assert_eq!(
        reason(&browser_only, "gpu"),
        "Your faculty set this lab to run in your browser."
    );
    assert_eq!(
        reason(&not_taking, "gpu"),
        "Machines are only for the lab notebooks your faculty assigned to you."
    );
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(studio.hub.running_spec(&studio.hub_user()?), None);
    Ok(())
}

#[tokio::test]
async fn without_a_hub_the_gpu_says_it_is_not_set_up_and_the_browser_still_opens() -> TestResult {
    let studio = studio(None, true).await?;
    enrolled(&studio);

    let offered = page(&studio, CHOICE).await?;
    let refused = start_on_gpu(&studio, CHOICE).await?;
    let browser = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{CHOICE}/start"),
            Some(&json!({ "runtime": "browser" })),
        )
        .await?;

    assert_eq!(
        reason(&offered, "gpu"),
        "GPU and server notebooks aren't set up yet."
    );
    assert_eq!(
        reason(&offered, "cpu_server"),
        "GPU and server notebooks aren't set up yet."
    );
    assert_eq!(reason(&offered, "browser"), Value::Null);
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(browser.status, StatusCode::OK, "{}", browser.text);
    assert_eq!(browser.json()?["runs_in"], "browser");
    Ok(())
}

#[tokio::test]
async fn a_used_daily_allowance_greys_the_gpu_out() -> TestResult {
    let studio = studio(hub()?, true).await?;
    enrolled(&studio);
    let admin = studio
        .person("Ravi Iyer", [Permission::FEATURES_MANAGE])
        .await?;
    let saved = studio
        .call_as(
            &admin,
            Method::PUT,
            "/api/settings/features/notebooks",
            Some(&json!({ "on": true, "policy": { "notebooks.student_gpu_minutes": 0 } })),
        )
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);

    let offered = page(&studio, CHOICE).await?;
    let refused = start_on_gpu(&studio, CHOICE).await?;

    assert_eq!(offered["runtime"]["minutes_left"], 0);
    assert_eq!(
        reason(&offered, "gpu"),
        "GPU time for lab notebooks is turned off."
    );
    assert_eq!(reason(&offered, "cpu_server"), Value::Null);
    assert_eq!(refused.status, StatusCode::CONFLICT);
    Ok(())
}

#[tokio::test]
async fn a_cpu_server_starts_without_a_gpu_and_uses_no_minutes() -> TestResult {
    let studio = studio(hub()?, true).await?;
    enrolled(&studio);

    let started = start_on(&studio, CHOICE, json!({ "runtime": "cpu_server" })).await?;
    let sessions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notebooks_gpu_sessions WHERE user_id = $1")
            .bind(studio.student.user().as_uuid())
            .fetch_one(studio.database.db().pool())
            .await?;

    assert_eq!(started.status, StatusCode::OK, "{}", started.text);
    assert_eq!(started.json()?["runs_in"], "server");
    let spec = studio.hub.running_spec(&studio.hub_user()?);
    assert_eq!(spec.as_ref().map(|spec| spec.gpu_gb), Some(None));
    assert_eq!(spec.map(|spec| spec.memory_mib.get()), Some(4096));
    assert_eq!(sessions, 0);
    Ok(())
}

#[tokio::test]
async fn the_chosen_gpu_share_goes_to_the_hub_and_an_unknown_one_is_refused() -> TestResult {
    let studio = studio(hub()?, true).await?;
    enrolled(&studio);

    let unknown = start_on(&studio, CHOICE, json!({ "runtime": "gpu", "gpu_gb": 12 })).await?;
    let started = start_on(&studio, CHOICE, json!({ "runtime": "gpu", "gpu_gb": 48 })).await?;

    assert_eq!(unknown.status, StatusCode::CONFLICT);
    assert_eq!(unknown.json()?["code"], "machine_closed");
    assert_eq!(started.status, StatusCode::OK, "{}", started.text);
    assert_eq!(
        studio
            .hub
            .running_spec(&studio.hub_user()?)
            .and_then(|spec| spec.gpu_gb),
        Some(48)
    );
    Ok(())
}

#[tokio::test]
async fn the_notebook_page_carries_the_lab_objective_and_steps() -> TestResult {
    let studio = studio(hub()?, true).await?;

    let opened = page(&studio, CHOICE).await?;

    assert_eq!(
        opened["objective"],
        "Predict which machines fail next week."
    );
    assert_eq!(
        opened["steps"],
        json!(["Load the sensor readings.", "Train a classifier."])
    );
    Ok(())
}

async fn stop_disabled(studio: &Studio) -> Result<bool, Failure> {
    let job = studio
        .jobs
        .iter()
        .find(|job| job.kind() == studio_plugin::events::STOP_NOTEBOOKS_JOB)
        .ok_or("no clean-up job")?;
    Ok(job
        .run(
            json!({ "user": studio.student.user().as_uuid() }),
            studio.state.clone(),
        )
        .await
        .is_ok())
}

async fn open_gpu_sessions(studio: &Studio) -> Result<i64, Failure> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM notebooks_gpu_sessions WHERE user_id = $1 AND stopped_at IS NULL",
    )
    .bind(studio.student.user().as_uuid())
    .fetch_one(studio.database.db().pool())
    .await?)
}

#[tokio::test]
async fn the_clean_up_job_stops_a_disabled_persons_server_and_their_gpu_minutes() -> TestResult {
    let studio = studio(hub()?, true).await?;
    enrolled(&studio);
    let started = start_on_gpu(&studio, CHOICE).await?;
    assert_eq!(started.status, StatusCode::OK, "{}", started.text);
    assert_eq!(open_gpu_sessions(&studio).await?, 1);

    let ran = stop_disabled(&studio).await?;

    assert!(ran);
    assert_eq!(studio.hub.running_spec(&studio.hub_user()?), None);
    assert_eq!(open_gpu_sessions(&studio).await?, 0);
    Ok(())
}

#[tokio::test]
async fn gpu_minutes_stop_even_when_the_hub_cannot_be_reached() -> TestResult {
    let studio = studio(hub()?, true).await?;
    enrolled(&studio);
    start_on_gpu(&studio, CHOICE).await?;
    studio
        .hub
        .faults()
        .fail_every_call(studio_ports::notebooks::NotebookError::Unavailable(
            "hub restarting".to_owned(),
        ));

    let ran = stop_disabled(&studio).await?;

    assert!(!ran);
    assert_eq!(open_gpu_sessions(&studio).await?, 0);
    Ok(())
}
