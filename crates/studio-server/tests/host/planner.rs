use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona;
use studio_planner::Planner;
use studio_plugin::Plugin;
use studio_server::planner::PlannerDirectory;
use uuid::Uuid;

use crate::support::{TestResult, host};

#[tokio::test]
async fn students_cannot_block_time_and_mentors_cannot_decide() -> TestResult {
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Planner::new(Arc::new(PlannerDirectory)))];
    let host = host(plugins).await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let mentor = host.sign_in(Persona::Faculty).await?;
    let student = host.sign_in(Persona::Student).await?;
    let block = json!({
        "startsAt": "2027-01-04T00:00:00Z",
        "endsAt": "2027-01-05T00:00:00Z",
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
                "startsAt": "2027-01-06T10:00:00Z",
                "minutes": 30,
                "reason": "Revision",
            })),
        )
        .await?;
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
    let student_books = host
        .send_as(
            &student,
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
            "/api/planner/calendar?from=2027-01-01T00:00:00Z&to=2027-01-31T00:00:00Z",
            None,
        )
        .await?;

    assert_eq!(student_block.status, StatusCode::FORBIDDEN);
    assert_eq!(mentor_block.status, StatusCode::FORBIDDEN);
    assert_eq!(practice.status, StatusCode::OK, "{}", practice.text);
    assert_eq!(mentor_decides.status, StatusCode::FORBIDDEN);
    assert_eq!(student_settings.status, StatusCode::FORBIDDEN);
    assert_eq!(student_books.status, StatusCode::FORBIDDEN);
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
