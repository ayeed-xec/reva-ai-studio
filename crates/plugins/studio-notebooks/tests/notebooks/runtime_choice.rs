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

async fn start_on_gpu(studio: &Studio, lab: uuid::Uuid) -> Result<crate::support::Reply, Failure> {
    studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{lab}/start"),
            Some(&json!({ "runtime": "gpu" })),
        )
        .await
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
    assert_eq!(before["runtime"]["gpu_open"], true);
    assert_eq!(before["runtime"]["minutes_left"], 30);
    assert_eq!(before["runtime"]["sizes_gb"], json!([48]));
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
    assert_eq!(browser_only["runtime"]["gpu_open"], false);
    assert_eq!(not_taking["runtime"]["gpu_open"], false);
    assert_eq!(
        not_taking["runtime"]["gpu_closed_because"],
        "A GPU is only for the lab notebooks your faculty assigned to you."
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

    assert_eq!(offered["runtime"]["gpu_open"], false);
    assert_eq!(
        offered["runtime"]["gpu_closed_because"],
        "GPU notebooks aren't set up yet."
    );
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
    assert_eq!(offered["runtime"]["gpu_open"], false);
    assert_eq!(
        offered["runtime"]["gpu_closed_because"],
        "GPU time for lab notebooks is turned off."
    );
    assert_eq!(refused.status, StatusCode::CONFLICT);
    Ok(())
}
