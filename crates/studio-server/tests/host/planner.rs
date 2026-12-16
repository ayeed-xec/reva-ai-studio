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

#[tokio::test]
async fn a_declined_practice_request_reaches_the_inbox_without_smtp() -> TestResult {
    use studio_notifications::{Notifications, SET_PREFERENCES};
    use studio_planner::{MANAGE, REQUEST};
    use studio_plugin::{Caller, UserId};
    use studio_ports::fakes::{CollectingNotifier, InMemoryRoster, InMemorySubmissions};
    use studio_ports::identity::EmailAddress;
    use studio_ports::notifier::{NotifyError, Recipient};
    use studio_server::runner::JobRunner;

    let notifier = Arc::new(CollectingNotifier::new());
    notifier
        .faults()
        .fail_every_call(NotifyError::UnsupportedRecipient(Recipient::Email(
            EmailAddress::new("student.one@example.org")?,
        )));
    let plugins: Vec<Box<dyn Plugin>> = vec![
        Box::new(Planner::new(Arc::new(PlannerDirectory))),
        Box::new(
            Notifications::new(
                notifier.clone(),
                Vec::new(),
                Arc::new(InMemoryRoster::new()),
                Arc::new(InMemorySubmissions::new()),
            )
            .mail_ready(false),
        ),
    ];
    let host = host(plugins).await?;
    let runner = JobRunner::new(
        host.state.clone(),
        host.metrics.clone(),
        host.registry.jobs(),
    );
    let student = Uuid::now_v7();
    let admin = Uuid::now_v7();
    for (id, name, email) in [
        (student, "Student One", "student.one@example.org"),
        (admin, "Admin One", "admin.one@example.org"),
    ] {
        sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(name)
            .bind(email)
            .execute(host.pool())
            .await?;
    }
    let starts = (host.clock.now() + Duration::days(5)).format(&Rfc3339)?;
    let asked = host
        .send(
            Method::POST,
            "/api/planner/requests",
            Some(Caller::new(UserId::from_uuid(student), [REQUEST])),
            Some(&json!({
                "kind": "practice",
                "startsAt": starts,
                "minutes": 30,
                "reason": "Revision",
            })),
        )
        .await?;
    assert_eq!(asked.status, StatusCode::OK, "{}", asked.text);
    let id = asked.json()?["id"].as_str().unwrap_or_default().to_owned();
    let declined = host
        .send(
            Method::POST,
            &format!("/api/planner/reservations/{id}/decide"),
            Some(Caller::new(UserId::from_uuid(admin), [MANAGE])),
            Some(&json!({ "approve": false, "reason": "The lab is full that day" })),
        )
        .await?;
    assert_eq!(declined.status, StatusCode::OK, "{}", declined.text);

    let mut messages = Vec::new();
    for _ in 0..100 {
        runner.tick().await?;
        let inbox = host
            .send(
                Method::GET,
                "/api/notifications/inbox",
                Some(Caller::new(UserId::from_uuid(student), [SET_PREFERENCES])),
                None,
            )
            .await?;
        messages = inbox.json()?["messages"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if !messages.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert_eq!(messages[0]["topic"], "decisions.practice_declined");
    assert!(
        messages[0]["body"]
            .as_str()
            .unwrap_or_default()
            .contains("The lab is full that day"),
        "{messages:?}"
    );
    Ok(())
}

#[tokio::test]
async fn only_admins_manage_gpus_and_shares() -> TestResult {
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Planner::new(Arc::new(PlannerDirectory)))];
    let host = host(plugins).await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let mentor = host.sign_in(Persona::Faculty).await?;
    let student = host.sign_in(Persona::Student).await?;
    let gpu = json!({
        "id": "lab-z",
        "node": "node-9",
        "gpuIndex": 0,
        "memoryGb": 96,
        "role": "student_lab",
        "inService": true,
    });

    let mentor_lists = host
        .send_as(&mentor, Method::GET, "/api/planner/gpus", None)
        .await?;
    let student_adds = host
        .send_as(&student, Method::POST, "/api/planner/gpus", Some(&gpu))
        .await?;
    let mentor_retires = host
        .send_as(
            &mentor,
            Method::PUT,
            "/api/planner/shares/lab-z-0",
            Some(&json!({ "inService": false })),
        )
        .await?;
    let admin_adds = host
        .send_as(&admin, Method::POST, "/api/planner/gpus", Some(&gpu))
        .await?;
    let admin_lists = host
        .send_as(&admin, Method::GET, "/api/planner/gpus", None)
        .await?;

    assert_eq!(mentor_lists.status, StatusCode::FORBIDDEN);
    assert_eq!(student_adds.status, StatusCode::FORBIDDEN);
    assert_eq!(mentor_retires.status, StatusCode::FORBIDDEN);
    assert_eq!(admin_adds.status, StatusCode::OK, "{}", admin_adds.text);
    assert_eq!(
        admin_adds.json()?["shares"].as_array().map(Vec::len),
        Some(4)
    );
    assert_eq!(admin_lists.status, StatusCode::OK, "{}", admin_lists.text);
    let listed = admin_lists.json()?;
    assert!(
        listed
            .as_array()
            .is_some_and(|gpus| gpus.iter().any(|gpu| gpu["id"] == "lab-z"))
    );
    Ok(())
}
