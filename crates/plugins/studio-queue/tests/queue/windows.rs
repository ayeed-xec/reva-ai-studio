use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::{Lab, Person, TestResult, job, lab};

fn window(
    starts: OffsetDateTime,
    ends: OffsetDateTime,
    shares: u32,
) -> Result<Value, time::error::Format> {
    Ok(json!({
        "starts_at": starts.format(&Rfc3339)?,
        "ends_at": ends.format(&Rfc3339)?,
        "gpu_shares": shares,
        "reason": "Pre-train a 7B model on all four GPU shares",
    }))
}

async fn requested(
    lab: &Lab,
    researcher: &Person,
    shares: u32,
) -> Result<String, Box<dyn std::error::Error>> {
    let now = lab.now();
    let answer = lab
        .post(
            researcher,
            "/windows",
            &window(now, now + Duration::hours(10), shares)?,
        )
        .await?;
    if answer.status != StatusCode::CREATED {
        return Err(format!(
            "requesting a window answered {}: {}",
            answer.status, answer.body
        )
        .into());
    }
    Ok(answer.body["id"]
        .as_str()
        .ok_or("the window has no id")?
        .to_owned())
}

#[tokio::test]
async fn an_approved_window_admits_a_larger_job_and_records_who_approved() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;
    let admin = lab.admin().await?;
    let id = requested(&lab, &researcher, 4).await?;

    let pending = lab
        .send(&admin, Method::GET, "/window-requests", None)
        .await?;
    assert_eq!(pending.body[0]["requester"], "Fixture researcher");
    assert_eq!(pending.body[0]["gpu_shares"], 4);
    let approved = lab
        .post(
            &admin,
            &format!("/window-requests/{id}/approve"),
            &Value::Null,
        )
        .await?;
    assert_eq!(approved.status, StatusCode::NO_CONTENT);

    lab.submitted(&researcher, &job("llama-7b", 4)).await?;

    let decided_by: Option<Uuid> =
        sqlx::query_scalar("SELECT decided_by FROM queue_windows WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(lab.pool())
            .await?;
    assert_eq!(decided_by, Some(admin.caller.user().as_uuid()));
    let workloads = lab.workloads().await?;
    assert_eq!(
        workloads[0].spec.gpu.as_ref().map(|gpu| gpu.count.get()),
        Some(4)
    );
    let shown = lab.board(&researcher).await?;
    assert_eq!(shown["windows"][0]["state"], "approved");
    Ok(())
}

#[tokio::test]
async fn a_requested_or_declined_window_admits_nothing() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;
    let admin = lab.admin().await?;
    let id = requested(&lab, &researcher, 4).await?;

    let while_requested = lab.post(&researcher, "/jobs", &job("llama-7b", 2)).await?;
    lab.post(
        &admin,
        &format!("/window-requests/{id}/decline"),
        &Value::Null,
    )
    .await?;
    let after_decline = lab.post(&researcher, "/jobs", &job("llama-7b", 2)).await?;
    let decided_twice = lab
        .post(
            &admin,
            &format!("/window-requests/{id}/approve"),
            &Value::Null,
        )
        .await?;

    assert_eq!(while_requested.status, StatusCode::CONFLICT);
    assert_eq!(after_decline.status, StatusCode::CONFLICT);
    assert_eq!(decided_twice.status, StatusCode::CONFLICT);
    Ok(())
}

#[tokio::test]
async fn refuses_a_window_in_weekday_working_hours() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;
    let tuesday_ten_am = lab.now() + Duration::hours(13);

    let answer = lab
        .post(
            &researcher,
            "/windows",
            &window(tuesday_ten_am, tuesday_ten_am + Duration::hours(2), 2)?,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(answer.body["code"], "window_not_allowed");
    assert!(
        answer
            .message()
            .starts_with("Whole-GPU windows run at night")
    );
    Ok(())
}

#[tokio::test]
async fn only_an_administrator_decides_windows() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;
    let id = requested(&lab, &researcher, 2).await?;

    let listed = lab
        .send(&researcher, Method::GET, "/window-requests", None)
        .await?;
    let approved = lab
        .post(
            &researcher,
            &format!("/window-requests/{id}/approve"),
            &Value::Null,
        )
        .await?;

    assert_eq!(listed.status, StatusCode::FORBIDDEN);
    assert_eq!(approved.status, StatusCode::FORBIDDEN);
    Ok(())
}
