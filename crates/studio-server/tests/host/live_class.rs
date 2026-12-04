use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_auth::persona::Persona;
use studio_db::TestDb;
use studio_gateway::Gateway;
use studio_grading::SubmissionStandings;
use studio_labs::{LabStandings, Labs};
use studio_plugin::{Clock, Plugin};
use studio_ports::fakes::{
    InMemoryBlobStore, InMemoryRoster, InMemorySubmissions, ScriptedInference,
};
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::{Host, TestResult, host_over};

async fn usage(
    pool: &PgPool,
    user: Uuid,
    at: OffsetDateTime,
    priority: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO gateway_usage
             (id, user_id, lab_id, priority, model, outcome, granted_completion_tokens,
              prompt_tokens, completion_tokens, queue_wait_ms, duration_ms, source, created_at, updated_at)
         VALUES ($1, $2, 'g09-sentiment', $3::gateway_priority, 'student-chat', 'completed',
                 128, 20, 40, 5, 900, 'lab', $4, $4)",
    )
    .bind(Uuid::now_v7())
    .bind(user)
    .bind(priority)
    .bind(at)
    .execute(pool)
    .await
    .map(drop)
}

async fn submission(
    pool: &PgPool,
    assignment: Uuid,
    student: Uuid,
    points: i32,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO grading_submissions
             (id, assignment_id, student_id, notebook_key, state, points_earned, points_possible,
              graded_at, created_at, updated_at)
         VALUES ($1, $2, $3, 'grading/notebook.ipynb', 'graded', $4, 4, $5, $5, $5)",
    )
    .bind(Uuid::now_v7())
    .bind(assignment)
    .bind(student)
    .bind(points)
    .bind(at)
    .execute(pool)
    .await
    .map(drop)
}

async fn publication(
    pool: &PgPool,
    batch: Uuid,
    opens_at: OffsetDateTime,
) -> Result<Uuid, sqlx::Error> {
    let (assignment, lab) = (Uuid::now_v7(), Uuid::now_v7());
    let mut work = pool.begin().await?;
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *work)
        .await?;
    sqlx::query(
        "INSERT INTO labs_assignments (id, lab_id, version, cohort_id, capacity, opens_at, due_at, published_by)
         VALUES ($1, $2, 1, $3, 'ready', $4, $4 + interval '7 days', $2)",
    )
    .bind(assignment)
    .bind(lab)
    .bind(batch)
    .bind(opens_at)
    .execute(&mut *work)
    .await?;
    sqlx::query(
        "INSERT INTO grading_assignments
             (assignment_id, lab_id, title, checks_key, time_limit_seconds, points_possible,
              cohort_id, due_at, created_at, updated_at)
         VALUES ($1, $2, 'Lab 4', 'grading/checks.py', 60, 4, $3, $4 + interval '7 days', $4, $4)",
    )
    .bind(assignment)
    .bind(lab)
    .bind(batch)
    .bind(opens_at)
    .execute(&mut *work)
    .await?;
    work.commit().await?;
    Ok(assignment)
}

struct Class {
    host: Host,
    cookie: String,
    batch: Uuid,
    students: [Uuid; 3],
}

async fn class_host() -> Result<Class, Box<dyn std::error::Error>> {
    let database = TestDb::new().await?;
    let pool = database.db().pool().clone();
    let roster = Arc::new(InMemoryRoster::new());
    let labs = Arc::new(LabStandings::new(pool.clone(), roster.clone()));
    let gateway = Gateway::new(Arc::new(ScriptedInference::new()), labs);
    let model_use = Arc::new(gateway.class_model_usage(pool.clone()));
    let plugins: Vec<Box<dyn Plugin>> = vec![
        Box::new(Labs::new(
            Arc::new(InMemoryBlobStore::new()),
            roster.clone(),
            Arc::new(InMemorySubmissions::new()),
            Arc::new(SubmissionStandings::new(pool)),
            model_use,
        )),
        Box::new(gateway),
    ];
    let host = host_over(database, plugins)?;
    let cookie = host.sign_in(Persona::Admin).await?;
    let batch = Uuid::now_v7();
    let students = [Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()];
    for (person, name) in students.iter().zip(["Diya", "Kabir", "Meera"]) {
        roster.enrol(
            BatchId::from_uuid(batch),
            RosterEntry {
                roll_number: format!("R{}", person.simple()),
                display_name: name.to_owned(),
                email: format!("{}@example.edu", person.simple()),
                person: Some(PersonId::from_uuid(*person)),
            },
        );
    }
    Ok(Class {
        host,
        cookie,
        batch,
        students,
    })
}

async fn running_session(class: &Class) -> Result<String, Box<dyn std::error::Error>> {
    let now = class.host.clock.now();
    let created = class
        .host
        .send_as(
            &class.cookie,
            Method::POST,
            "/api/labs/class-slots",
            Some(&json!({
                "cohort_id": class.batch,
                "name": "Y3 Batch 1, Thursday lab",
                "starts_at": (now - Duration::minutes(30)).format(&Rfc3339)?,
                "ends_at": (now + Duration::minutes(90)).format(&Rfc3339)?,
            })),
        )
        .await?;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    Ok(created.json()?["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned())
}

async fn fill_tables(class: &Class) -> Result<(), sqlx::Error> {
    let pool = class.host.pool();
    let now = class.host.clock.now();
    let [diya, kabir, meera] = class.students;
    let assignment = publication(pool, class.batch, now - Duration::days(1)).await?;
    for (student, minutes) in [
        (diya, 2),
        (diya, 5),
        (diya, 20),
        (kabir, 8),
        (kabir, 25),
        (meera, 25),
    ] {
        usage(
            pool,
            student,
            now - Duration::minutes(minutes),
            "live_class",
        )
        .await?;
    }
    usage(pool, diya, now - Duration::hours(2), "live_class").await?;
    submission(pool, assignment, diya, 4, now - Duration::minutes(3)).await?;
    submission(pool, assignment, kabir, 0, now - Duration::minutes(6)).await
}

#[tokio::test]
async fn the_live_view_counts_what_the_usage_and_submission_tables_hold() -> TestResult {
    let class = class_host().await?;
    let session = running_session(&class).await?;
    fill_tables(&class).await?;

    let live = class
        .host
        .send_as(
            &class.cookie,
            Method::GET,
            &format!("/api/labs/class-slots/{session}/live"),
            None,
        )
        .await?;

    assert_eq!(live.status, StatusCode::OK, "{}", live.text);
    let body = live.json()?;
    assert_eq!(body["on_class_list"], 3);
    assert_eq!(body["here_now"], 2);
    assert_eq!(body["done"], 1);
    assert_eq!(body["stuck"], 1);
    assert_eq!(body["working"], 1);
    assert_eq!(body["waiting_for_model"], 0);
    assert_eq!(body["answer_length"]["usual"], 128);
    let requests: Vec<(&str, i64)> = body["students"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|student: &Value| {
            (
                student["name"].as_str().unwrap_or_default(),
                student["model_requests"].as_i64().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(requests, [("Kabir", 2), ("Meera", 1), ("Diya", 3)]);
    Ok(())
}
