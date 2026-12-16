use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona;
use studio_planner::Planner;
use studio_plugin::{Clock, Plugin};
use studio_server::planner::PlannerDirectory;
use time::Duration;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::support::{Host, TestResult, host};

#[tokio::test]
async fn students_cannot_block_time_and_mentors_cannot_decide() -> TestResult {
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Planner::new(Arc::new(PlannerDirectory)))];
    let host = host(plugins).await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let mentor = host.sign_in(Persona::Faculty).await?;
    let student = host.sign_in(Persona::Student).await?;
    let soon = |days: i64| {
        (host.clock.now() + Duration::days(days))
            .format(&Rfc3339)
            .unwrap_or_default()
    };
    let block = json!({
        "startsAt": soon(3),
        "endsAt": soon(4),
        "reason": "Holiday",
    });

    let student_block = host
        .send_as(&student, Method::POST, "/api/planner/blocks", Some(&block))
        .await?;
    let mentor_block = host
        .send_as(&mentor, Method::POST, "/api/planner/blocks", Some(&block))
        .await?;
    let practice = host
        .send_as(
            &student,
            Method::POST,
            "/api/planner/requests",
            Some(&json!({
                "kind": "practice",
                "startsAt": soon(5),
                "minutes": 30,
                "reason": "Revision",
            })),
        )
        .await?;
    assert_eq!(practice.status, StatusCode::OK, "{}", practice.text);
    let id = practice.json()?["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let decision = json!({ "approve": false, "reason": "No" });
    let mentor_decides = host
        .send_as(
            &mentor,
            Method::POST,
            &format!("/api/planner/reservations/{id}/decide"),
            Some(&decision),
        )
        .await?;
    let student_settings = host
        .send_as(&student, Method::GET, "/api/planner/settings", None)
        .await?;
    let admin_block = host
        .send_as(&admin, Method::POST, "/api/planner/blocks", Some(&block))
        .await?;
    let admin_decides = host
        .send_as(
            &admin,
            Method::POST,
            &format!("/api/planner/reservations/{id}/decide"),
            Some(&decision),
        )
        .await?;
    let calendar = host
        .send_as(
            &student,
            Method::GET,
            &format!(
                "/api/planner/calendar?from={}&to={}",
                soon(0).replace('+', "%2B"),
                soon(10).replace('+', "%2B")
            ),
            None,
        )
        .await?;

    refusals(&host, &mentor, &student, &id, &soon).await?;
    assert_eq!(student_block.status, StatusCode::FORBIDDEN);
    assert_eq!(mentor_block.status, StatusCode::FORBIDDEN);
    assert_eq!(practice.status, StatusCode::OK, "{}", practice.text);
    assert_eq!(mentor_decides.status, StatusCode::FORBIDDEN);
    assert_eq!(student_settings.status, StatusCode::FORBIDDEN);
    assert_eq!(admin_block.status, StatusCode::OK, "{}", admin_block.text);
    assert_eq!(
        admin_decides.status,
        StatusCode::OK,
        "{}",
        admin_decides.text
    );
    assert_eq!(admin_decides.json()?["state"], "declined");
    assert_eq!(calendar.status, StatusCode::OK, "{}", calendar.text);
    assert_eq!(calendar.json()?.as_array().map(Vec::len), Some(2));
    Ok(())
}

async fn refusals(
    host: &Host,
    mentor: &str,
    student: &str,
    id: &str,
    soon: &dyn Fn(i64) -> String,
) -> TestResult {
    let student_books_body = Some(json!({
        "cohortId": Uuid::new_v4(),
        "assignmentId": null,
        "labId": Uuid::new_v4(),
        "labVersion": 1,
        "startsAt": soon(2),
        "minutes": 60,
        "repeatWeeks": 0,
    }));
    let student_previews = host
        .send_as(
            student,
            Method::POST,
            "/api/planner/preview",
            Some(&json!({
                "cohortId": Uuid::new_v4(),
                "assignmentId": null,
                "labId": Uuid::new_v4(),
                "labVersion": 1,
                "startsAt": "2027-01-04T09:00:00Z",
                "minutes": 60,
                "repeatWeeks": 0,
            })),
        )
        .await?;
    let books = student_books_body.as_ref();
    assert_eq!(student_previews.status, StatusCode::FORBIDDEN);
    let mentor_settings = host
        .send_as(
            mentor,
            Method::PUT,
            "/api/planner/settings",
            Some(&json!({})),
        )
        .await?;
    let mentor_rules = host
        .send_as(
            mentor,
            Method::PUT,
            "/api/planner/approval-rules",
            Some(&json!([])),
        )
        .await?;
    let student_books = host
        .send_as(student, Method::POST, "/api/planner/labs", books)
        .await?;
    let mentor_cancels = host
        .send_as(
            mentor,
            Method::POST,
            &format!("/api/planner/reservations/{id}/cancel"),
            Some(&json!({ "reason": "Not mine" })),
        )
        .await?;
    let student_personal = host
        .send_as(
            student,
            Method::POST,
            "/api/planner/requests",
            Some(&json!({ "kind": "personal", "startsAt": soon(6), "minutes": 30, "reason": "" })),
        )
        .await?;
    let anonymous = host
        .send(Method::GET, "/api/planner/settings", None, None)
        .await?;

    assert_eq!(mentor_settings.status, StatusCode::FORBIDDEN);
    assert_eq!(mentor_rules.status, StatusCode::FORBIDDEN);
    assert_eq!(student_books.status, StatusCode::FORBIDDEN);
    assert_eq!(
        mentor_cancels.status,
        StatusCode::FORBIDDEN,
        "{}",
        mentor_cancels.text
    );
    assert_eq!(
        student_personal.status,
        StatusCode::FORBIDDEN,
        "{}",
        student_personal.text
    );
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    Ok(())
}
