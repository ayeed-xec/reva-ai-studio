use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona;
use studio_planner::Planner;
use studio_planner::gpus::cluster::ClusterSource;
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

async fn inbox_of(
    host: &Host,
    runner: &studio_server::runner::JobRunner,
    user: Uuid,
    topic: &str,
) -> Result<Vec<serde_json::Value>, Box<dyn std::error::Error>> {
    use studio_notifications::SET_PREFERENCES;
    use studio_plugin::{Caller, UserId};
    let mut found = Vec::new();
    for _ in 0..100 {
        runner.tick().await?;
        let inbox = host
            .send(
                Method::GET,
                "/api/notifications/inbox",
                Some(Caller::new(UserId::from_uuid(user), [SET_PREFERENCES])),
                None,
            )
            .await?;
        found = inbox.json()?["messages"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|message| message["topic"] == topic)
            .collect();
        if !found.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    Ok(found)
}

async fn seeded_lab(host: &Host) -> Result<(Uuid, Uuid, Uuid, Uuid), Box<dyn std::error::Error>> {
    let pool = host.pool();
    let (mentor, student, other) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    for (id, name) in [
        (mentor, "Mentor One"),
        (student, "Student One"),
        (other, "Mentor Two"),
    ] {
        sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(name)
            .bind(format!("{}@example.org", id.simple()))
            .execute(pool)
            .await?;
    }
    let cohort = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people_cohorts (id, name, year_of_study) VALUES ($1, 'Generated batch', 1)",
    )
    .bind(cohort)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source)
         SELECT gen_random_uuid(), $1, roles.id, 'batch', $2, 'admin' FROM roles WHERE roles.key = 'batch_teacher'",
    )
    .bind(mentor)
    .bind(cohort)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO people_enrolments (id, cohort_id, roll_number, display_name, email)
         SELECT gen_random_uuid(), $1, 'R01', 'Student One', email FROM users WHERE id = $2",
    )
    .bind(cohort)
    .bind(student)
    .execute(pool)
    .await?;
    sqlx::query("INSERT INTO planner_gpus (id, node, gpu_index, memory_gb, role) VALUES ('lab-a', 'node-1', 0, 96, 'student_lab') ON CONFLICT DO NOTHING")
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO planner_shares (id, gpu_id, share_index, memory_gb) VALUES ('lab-a-0', 'lab-a', 0, 24) ON CONFLICT DO NOTHING")
        .execute(pool)
        .await?;
    let now = host.clock.now();
    let reservation = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, requested_by, lab_id, lab_version)
         VALUES ($1, 'lab', 'confirmed', $2, 'Generated lab', $3, $4, $5, $6, 1)",
    )
    .bind(reservation)
    .bind(cohort)
    .bind(now + Duration::days(2))
    .bind(now + Duration::days(2) + Duration::hours(2))
    .bind(mentor)
    .bind(Uuid::now_v7())
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO planner_turns (id, reservation_id, user_id, share_id, slot, starts_at, ends_at)
         VALUES ($1, $2, $3, 'lab-a-0', 0, $4, $5)",
    )
    .bind(Uuid::now_v7())
    .bind(reservation)
    .bind(student)
    .bind(now + Duration::days(2))
    .bind(now + Duration::days(2) + Duration::minutes(30))
    .execute(pool)
    .await?;
    Ok((mentor, student, other, reservation))
}

async fn inbox_host() -> Result<(Host, studio_server::runner::JobRunner), Box<dyn std::error::Error>>
{
    inbox_host_with(Planner::new(Arc::new(PlannerDirectory))).await
}

async fn inbox_host_with(
    planner: Planner,
) -> Result<(Host, studio_server::runner::JobRunner), Box<dyn std::error::Error>> {
    use studio_notifications::Notifications;
    use studio_ports::fakes::{CollectingNotifier, InMemoryRoster, InMemorySubmissions};
    use studio_ports::identity::EmailAddress;
    use studio_ports::notifier::{NotifyError, Recipient};
    use studio_server::runner::JobRunner;

    let notifier = Arc::new(CollectingNotifier::new());
    notifier
        .faults()
        .fail_every_call(NotifyError::UnsupportedRecipient(Recipient::Email(
            EmailAddress::new("nobody@example.org")?,
        )));
    let plugins: Vec<Box<dyn Plugin>> = vec![
        Box::new(planner),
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
    Ok((host, runner))
}

async fn outsiders_are_refused(
    host: &Host,
    reservation: Uuid,
    student: Uuid,
    other: Uuid,
) -> TestResult {
    use studio_planner::{BOOK, VIEW};
    use studio_plugin::{Caller, UserId};
    for path in [
        format!("/api/planner/reservations/{reservation}/attendance"),
        "/api/planner/live".to_owned(),
    ] {
        let refused = host
            .send(
                Method::GET,
                &path,
                Some(Caller::new(UserId::from_uuid(student), [VIEW])),
                None,
            )
            .await?;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{path}");
    }
    let other_attendance = host
        .send(
            Method::GET,
            &format!("/api/planner/reservations/{reservation}/attendance"),
            Some(Caller::new(UserId::from_uuid(other), [VIEW, BOOK])),
            None,
        )
        .await?;
    assert_eq!(other_attendance.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn cancelling_a_lab_frees_seats_and_mentor_messages_reach_the_inbox() -> TestResult {
    use studio_planner::{BOOK, VIEW};
    use studio_plugin::{Caller, UserId};

    let (host, runner) = inbox_host().await?;
    let pool = host.pool();
    let (mentor, student, other, reservation) = seeded_lab(&host).await?;
    let as_mentor = || Some(Caller::new(UserId::from_uuid(mentor), [VIEW, BOOK]));
    let live_path = format!("/api/planner/reservations/{reservation}/live");

    let seen = host
        .send(Method::GET, &live_path, as_mentor(), None)
        .await?;
    assert_eq!(seen.status, StatusCode::OK, "{}", seen.text);
    assert_eq!(seen.json()?["students"][0]["status"], "not_joined");
    let by_student = host
        .send(
            Method::GET,
            &live_path,
            Some(Caller::new(UserId::from_uuid(student), [VIEW])),
            None,
        )
        .await?;
    assert_eq!(by_student.status, StatusCode::FORBIDDEN);
    outsiders_are_refused(&host, reservation, student, other).await?;
    let by_other = host
        .send(
            Method::GET,
            &live_path,
            Some(Caller::new(UserId::from_uuid(other), [VIEW, BOOK])),
            None,
        )
        .await?;
    assert_eq!(by_other.status, StatusCode::FORBIDDEN, "{}", by_other.text);

    let sent = host
        .send(
            Method::POST,
            &format!("{live_path}/messages"),
            as_mentor(),
            Some(&json!({ "studentId": student, "body": "Bring your dataset notes." })),
        )
        .await?;
    assert_eq!(sent.status, StatusCode::OK, "{}", sent.text);
    let mine = host
        .send(
            Method::GET,
            "/api/planner/messages",
            Some(Caller::new(UserId::from_uuid(student), [VIEW])),
            None,
        )
        .await?;
    assert_eq!(
        mine.json()?["messages"][0]["body"],
        "Bring your dataset notes."
    );
    let told = inbox_of(&host, &runner, student, "decisions.mentor_message").await?;
    assert_eq!(told.len(), 1, "{told:?}");

    let cancelled = host
        .send(
            Method::POST,
            &format!("/api/planner/reservations/{reservation}/cancel"),
            as_mentor(),
            Some(&json!({ "reason": "The lab moves to next week" })),
        )
        .await?;
    assert_eq!(cancelled.status, StatusCode::OK, "{}", cancelled.text);
    let held: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM planner_turns WHERE reservation_id = $1 AND state IN ('planned', 'notified', 'active')",
    )
    .bind(reservation)
    .fetch_one(pool)
    .await?;
    assert_eq!(held, 0);
    let notice = inbox_of(&host, &runner, student, "decisions.reservation_cancelled").await?;
    assert_eq!(notice.len(), 1, "{notice:?}");
    assert!(
        notice[0]["body"]
            .as_str()
            .unwrap_or_default()
            .contains("The lab moves to next week"),
        "{notice:?}"
    );
    Ok(())
}

#[tokio::test]
async fn students_see_their_practice_quota_and_requests() -> TestResult {
    use studio_planner::REQUEST;
    use studio_plugin::{Caller, UserId};

    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Planner::new(Arc::new(PlannerDirectory)))];
    let host = host(plugins).await?;
    let student = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, 'Student One', 'quota.one@example.org')")
        .bind(student)
        .execute(host.pool())
        .await?;
    let caller = || Some(Caller::new(UserId::from_uuid(student), [REQUEST]));
    let empty = host
        .send(Method::GET, "/api/planner/practice", caller(), None)
        .await?;
    assert_eq!(empty.status, StatusCode::OK, "{}", empty.text);
    assert_eq!(empty.json()?["remainingMinutes"], 60);
    let now = host.clock.now();
    let starts = now + Duration::hours(2);
    let asked = host
        .send(
            Method::POST,
            "/api/planner/requests",
            caller(),
            Some(&json!({
                "kind": "practice",
                "startsAt": starts.format(&Rfc3339)?,
                "minutes": 20,
                "reason": "Revision",
            })),
        )
        .await?;
    assert_eq!(asked.status, StatusCode::OK, "{}", asked.text);
    let summary = host
        .send(Method::GET, "/api/planner/practice", caller(), None)
        .await?
        .json()?;
    let monday = |at: time::OffsetDateTime| {
        at.date() - Duration::days(i64::from(at.weekday().number_days_from_monday()))
    };
    let same_week = monday(now) == monday(starts);
    if same_week {
        assert_eq!(summary["usedMinutes"], 20);
        assert_eq!(summary["remainingMinutes"], 40);
    }
    assert_eq!(summary["requests"].as_array().map(Vec::len), Some(1));
    assert_eq!(summary["requests"][0]["kind"], "practice");
    Ok(())
}

async fn measured_lab(host: &Host, reservation: Uuid, author: Uuid) -> TestResult {
    let pool = host.pool();
    let lab = Uuid::now_v7();
    sqlx::query("INSERT INTO labs_labs (id, slug, title, summary, created_by) VALUES ($1, $2, 'Generated lab', '', $3)")
        .bind(lab)
        .bind(format!("L{}", &lab.simple().to_string()[..12]))
        .bind(author)
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO labs_versions (lab_id, number, rung, runtime, memory_mb, input_tokens, output_tokens) VALUES ($1, 1, 'cpu_only', 'server', 4096, 1, 1)")
        .bind(lab)
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, device, minutes, measured_seconds, measured_memory_mb, measured_at) VALUES ($1, $2, 1, 0, 'Train', 'gpu', 20, 60, 20000, now())")
        .bind(Uuid::now_v7())
        .bind(lab)
        .execute(pool)
        .await?;
    sqlx::query("UPDATE labs_versions SET published_at = now() WHERE lab_id = $1")
        .bind(lab)
        .execute(pool)
        .await?;
    sqlx::query("UPDATE planner_reservations SET lab_id = $2 WHERE id = $1")
        .bind(reservation)
        .bind(lab)
        .execute(pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn only_the_batch_mentor_or_an_admin_changes_a_lab_plan_and_students_hear_of_it() -> TestResult
{
    use studio_planner::{BOOK, MANAGE, VIEW};
    use studio_plugin::{Caller, UserId};

    let (host, runner) = inbox_host().await?;
    let (mentor, student, other, reservation) = seeded_lab(&host).await?;
    measured_lab(&host, reservation, mentor).await?;
    let path = format!("/api/planner/reservations/{reservation}/plan");
    let caller = |user: Uuid, manage: bool| {
        Some(if manage {
            Caller::new(UserId::from_uuid(user), [VIEW, BOOK, MANAGE])
        } else {
            Caller::new(UserId::from_uuid(user), [VIEW, BOOK])
        })
    };
    let two_groups = json!({ "groups": 2 });
    let packed = json!({ "studentsPerShare": 2 });

    let by_student = host
        .send(
            Method::PUT,
            &path,
            Some(Caller::new(UserId::from_uuid(student), [VIEW])),
            Some(&two_groups),
        )
        .await?;
    assert_eq!(by_student.status, StatusCode::FORBIDDEN);
    let by_other = host
        .send(Method::PUT, &path, caller(other, false), Some(&two_groups))
        .await?;
    assert_eq!(by_other.status, StatusCode::FORBIDDEN, "{}", by_other.text);
    let mentor_packs = host
        .send(Method::PUT, &path, caller(mentor, false), Some(&packed))
        .await?;
    assert_eq!(
        mentor_packs.status,
        StatusCode::FORBIDDEN,
        "{}",
        mentor_packs.text
    );

    let shown = host
        .send(Method::GET, &path, caller(mentor, false), None)
        .await?;
    assert_eq!(shown.status, StatusCode::OK, "{}", shown.text);
    assert_eq!(shown.json()?["groups"], 1);
    let previewed = host
        .send(
            Method::POST,
            &format!("{path}/preview"),
            caller(mentor, false),
            Some(&two_groups),
        )
        .await?;
    assert_eq!(previewed.status, StatusCode::OK, "{}", previewed.text);
    assert_eq!(previewed.json()?["turnMinutes"], 60);
    let saved = host
        .send(Method::PUT, &path, caller(mentor, false), Some(&two_groups))
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    assert_eq!(saved.json()?["workingMinutes"], 55);
    let told = inbox_of(&host, &runner, student, "decisions.turn_moved").await?;
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0]["body"]
            .as_str()
            .unwrap_or_default()
            .contains("now runs from"),
        "{told:?}"
    );

    let no_reason = host
        .send(Method::PUT, &path, caller(other, true), Some(&packed))
        .await?;
    assert_eq!(
        no_reason.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        no_reason.text
    );
    let admin_packs = host
        .send(
            Method::PUT,
            &path,
            caller(other, true),
            Some(&json!({ "studentsPerShare": 2, "reason": "Smaller model this week" })),
        )
        .await?;
    assert_eq!(admin_packs.status, StatusCode::OK, "{}", admin_packs.text);
    assert!(admin_packs.json()?["memoryWarning"].is_string());
    Ok(())
}

#[tokio::test]
async fn taking_a_booked_share_out_of_service_tells_the_student_and_the_mentor() -> TestResult {
    use studio_planner::{MANAGE, VIEW};
    use studio_plugin::{Caller, UserId};

    let (host, runner) = inbox_host().await?;
    let (mentor, student, _, reservation) = seeded_lab(&host).await?;
    let pool = host.pool();
    let gpu = format!("lab-q-{}", &Uuid::now_v7().simple().to_string()[20..]);
    let share = format!("{gpu}-0");
    sqlx::query("INSERT INTO planner_gpus (id, node, gpu_index, memory_gb, role) VALUES ($1, $1, 0, 96, 'student_lab')")
        .bind(&gpu)
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO planner_shares (id, gpu_id, share_index, memory_gb) VALUES ($1, $2, 0, 24)",
    )
    .bind(&share)
    .bind(&gpu)
    .execute(pool)
    .await?;
    sqlx::query("UPDATE planner_turns SET share_id = $2 WHERE reservation_id = $1")
        .bind(reservation)
        .bind(&share)
        .execute(pool)
        .await?;
    let admin = Some(Caller::new(UserId::from_uuid(mentor), [VIEW, MANAGE]));
    let path = format!("/api/planner/shares/{share}");

    let refused = host
        .send(
            Method::PUT,
            &path,
            admin.clone(),
            Some(&json!({ "inService": false })),
        )
        .await?;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text);
    let taken = host
        .send(
            Method::PUT,
            &path,
            admin,
            Some(&json!({ "inService": false, "overrideReason": "Card failed" })),
        )
        .await?;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.text);

    let student_told = inbox_of(&host, &runner, student, "decisions.turn_stranded").await?;
    assert_eq!(student_told.len(), 1, "{student_told:?}");
    let body = student_told[0]["body"].as_str().unwrap_or_default();
    assert!(body.contains("Generated lab"), "{body}");
    assert!(body.contains("ask your mentor"), "{body}");
    let mentor_told = inbox_of(&host, &runner, mentor, "decisions.turn_stranded").await?;
    assert_eq!(mentor_told.len(), 1, "{mentor_told:?}");
    assert!(
        mentor_told[0]["body"]
            .as_str()
            .unwrap_or_default()
            .contains("1 confirmed GPU turns in Generated lab"),
        "{mentor_told:?}"
    );
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE path = $1 AND request_id LIKE '%Card failed%'",
    )
    .bind(&path)
    .fetch_one(pool)
    .await?;
    assert_eq!(audited, 1);
    Ok(())
}

const CLUSTER_TOKEN: &str = "generated-cluster-token";

async fn fake_cluster(
    nodes: serde_json::Value,
) -> Result<(ClusterSource, std::path::PathBuf), Box<dyn std::error::Error>> {
    use axum::http::HeaderMap;
    use axum::response::IntoResponse;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let app = axum::Router::new().route(
        "/api/v1/nodes",
        axum::routing::get(move |headers: HeaderMap| {
            let nodes = nodes.clone();
            async move {
                let wanted = format!("Bearer {CLUSTER_TOKEN}");
                if headers
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                    != Some(wanted.as_str())
                {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                axum::Json(json!({ "kind": "NodeList", "metadata": {}, "items": nodes }))
                    .into_response()
            }
        }),
    );
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let token = std::env::temp_dir().join(format!("host-import-{}", Uuid::now_v7().simple()));
    std::fs::write(&token, CLUSTER_TOKEN)?;
    Ok((
        ClusterSource::Api {
            url: format!("http://{address}"),
            token_file: token.clone(),
            ca_file: None,
        },
        token,
    ))
}

fn gpu_node(name: &str, count: u32) -> serde_json::Value {
    json!({
        "metadata": {"name": name, "labels": {
            "nvidia.com/gpu.product": "NVIDIA-H100-NVL",
            "nvidia.com/gpu.memory": "97871",
            "nvidia.com/gpu.count": count.to_string()
        }},
        "spec": {},
        "status": {
            "capacity": {"nvidia.com/gpu": count.to_string()},
            "allocatable": {"nvidia.com/gpu": count.to_string()},
            "conditions": [{"type": "Ready", "status": "True"}]
        }
    })
}

#[tokio::test]
async fn only_admins_import_gpus_and_errors_name_the_fix() -> TestResult {
    let outside = ClusterSource::InCluster {
        account: std::path::PathBuf::from("/nonexistent"),
        host: None,
        port: None,
    };
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(
        Planner::new(Arc::new(PlannerDirectory)).importing_from(outside),
    )];
    let host = host(plugins).await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let mentor = host.sign_in(Persona::Faculty).await?;
    let student = host.sign_in(Persona::Student).await?;
    let apply = json!({ "add": ["node-2-g0"] });

    let mentor_previews = host
        .send_as(&mentor, Method::GET, "/api/planner/gpus/import", None)
        .await?;
    let student_applies = host
        .send_as(
            &student,
            Method::POST,
            "/api/planner/gpus/import",
            Some(&apply),
        )
        .await?;
    let mentor_applies = host
        .send_as(
            &mentor,
            Method::POST,
            "/api/planner/gpus/import",
            Some(&apply),
        )
        .await?;
    let admin_previews = host
        .send_as(&admin, Method::GET, "/api/planner/gpus/import", None)
        .await?;

    assert_eq!(mentor_previews.status, StatusCode::FORBIDDEN);
    assert_eq!(student_applies.status, StatusCode::FORBIDDEN);
    assert_eq!(mentor_applies.status, StatusCode::FORBIDDEN);
    assert_eq!(
        admin_previews.status,
        StatusCode::BAD_GATEWAY,
        "{}",
        admin_previews.text
    );
    let problem = admin_previews.json()?;
    assert_eq!(problem["code"], "cluster_not_configured");
    assert!(
        problem["message"]
            .as_str()
            .is_some_and(|message| message.contains("gpu_import.api_url"))
    );
    let gpus: i64 = sqlx::query_scalar("SELECT count(*) FROM planner_gpus")
        .fetch_one(host.pool())
        .await?;
    assert_eq!(gpus, 0);
    Ok(())
}

#[tokio::test]
async fn admin_imports_from_the_cluster_and_stranded_turns_are_told() -> TestResult {
    let (source, token) = fake_cluster(json!([gpu_node("node-2", 1)])).await?;
    let (host, runner) =
        inbox_host_with(Planner::new(Arc::new(PlannerDirectory)).importing_from(source)).await?;
    let (mentor, student, _, _) = seeded_lab(&host).await?;
    let admin = host.sign_in(Persona::Admin).await?;

    let preview = host
        .send_as(&admin, Method::GET, "/api/planner/gpus/import", None)
        .await?;
    assert_eq!(preview.status, StatusCode::OK, "{}", preview.text);
    let view = preview.json()?;
    assert_eq!(view["source"], "rancher");
    assert_eq!(view["added"][0]["id"], "node-2-g0");
    assert_eq!(view["added"][0]["memoryGb"], 96);
    assert_eq!(view["missing"][0]["id"], "lab-a");
    assert_eq!(view["missing"][0]["bookedTurns"], 1);

    let request = json!({ "add": ["node-2-g0"], "retire": ["lab-a"] });
    let refused = host
        .send_as(
            &admin,
            Method::POST,
            "/api/planner/gpus/import",
            Some(&request),
        )
        .await?;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text);
    let applied = host
        .send_as(
            &admin,
            Method::POST,
            "/api/planner/gpus/import",
            Some(&json!({
                "add": ["node-2-g0"],
                "retire": ["lab-a"],
                "overrideReason": "Node moved to another rack",
            })),
        )
        .await?;
    assert_eq!(applied.status, StatusCode::OK, "{}", applied.text);
    let result = applied.json()?;
    assert_eq!(result["added"], json!(["node-2-g0"]));
    assert_eq!(result["retired"], json!(["lab-a"]));
    let student_told = inbox_of(&host, &runner, student, "decisions.turn_stranded").await?;
    let mentor_told = inbox_of(&host, &runner, mentor, "decisions.turn_stranded").await?;
    assert_eq!(student_told.len(), 1);
    assert_eq!(mentor_told.len(), 1);
    let _ = std::fs::remove_file(token);
    Ok(())
}
