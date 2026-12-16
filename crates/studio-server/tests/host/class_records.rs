use std::error::Error;

use sqlx::PgPool;
use studio_db::TestDb;
use studio_ports::class_records::{ClassRecords, Mark};
use studio_server::class_records::HostClassRecords;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

fn at(minute: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_798_790_400).unwrap_or(OffsetDateTime::UNIX_EPOCH)
        + Duration::minutes(minute)
}

async fn student(pool: &PgPool, cohort: Uuid, roll: &str) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    let email = format!("{}@example.org", id.simple());
    sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, 'Generated account', $2)")
        .bind(id)
        .bind(&email)
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO people_enrolments (id, cohort_id, roll_number, display_name, email) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(Uuid::new_v4())
    .bind(cohort)
    .bind(roll)
    .bind(format!("Generated student {roll}"))
    .bind(&email)
    .execute(pool)
    .await?;
    Ok(id)
}

async fn lab(pool: &PgPool, cohort: Uuid, mentor: Uuid, starts: i64) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, requested_by, lab_id, lab_version)
         VALUES ($1, 'lab', 'confirmed', $2, 'Generated lab', $3, $4, $5, $6, 1)",
    )
    .bind(id)
    .bind(cohort)
    .bind(at(starts))
    .bind(at(starts + 120))
    .bind(mentor)
    .bind(Uuid::new_v4())
    .execute(pool)
    .await?;
    Ok(id)
}

async fn marked(
    pool: &PgPool,
    reservation: Uuid,
    user: Uuid,
    (joined, present, completed): (bool, bool, bool),
    corrected_by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO planner_attendance (reservation_id, user_id, auto_present, auto_completed, auto_joined, present, completed,
            gpu_minutes, corrected_by, updated_at)
         VALUES ($1, $2, $4, $5, $3, $4, $5, 12, $6, $7)",
    )
    .bind(reservation)
    .bind(user)
    .bind(joined)
    .bind(present)
    .bind(completed)
    .bind(corrected_by)
    .bind(at(0))
    .execute(pool)
    .await?;
    Ok(())
}

#[tokio::test]
async fn sessions_carry_marks_only_for_the_batches_asked() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
    for (id, name) in [(a, "Batch A"), (b, "Batch B")] {
        sqlx::query("INSERT INTO people_cohorts (id, name, year_of_study) VALUES ($1, $2, 1)")
            .bind(id)
            .bind(name)
            .execute(pool)
            .await?;
    }
    let mentor = student(pool, a, "M0").await?;
    let first = student(pool, a, "A1").await?;
    let second = student(pool, a, "A2").await?;
    let outsider = student(pool, b, "B1").await?;
    let in_a = lab(pool, a, mentor, 0).await?;
    let in_b = lab(pool, b, mentor, 0).await?;
    lab(pool, a, mentor, 60 * 24 * 30).await?;
    marked(pool, in_a, first, (true, true, true), None).await?;
    marked(pool, in_a, second, (true, false, false), Some(mentor)).await?;
    marked(pool, in_b, outsider, (false, false, false), None).await?;
    sqlx::query("INSERT INTO planner_attendance_runs (reservation_id, marked_at, finalised_at) VALUES ($1, $2, $2)")
        .bind(in_a)
        .bind(at(150))
        .execute(pool)
        .await?;

    let records = HostClassRecords::new(pool.clone());
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source)
         SELECT gen_random_uuid(), $1, roles.id, 'batch', $2, 'admin' FROM roles WHERE roles.key = 'batch_teacher'",
    )
    .bind(mentor)
    .bind(a)
    .execute(pool)
    .await?;
    let taught = records.batches(Some(mentor)).await?;
    assert_eq!(taught.len(), 1);
    assert_eq!(taught[0].name, "Batch A");
    assert_eq!(records.batches(None).await?.len(), 2);
    assert_eq!(records.batches(Some(first)).await?, Vec::new());
    let sessions = records.sessions(Some(&[a]), at(-60), at(60 * 24)).await?;
    assert_eq!(sessions.len(), 1);
    let session = &sessions[0];
    assert_eq!(session.reservation_id, in_a);
    assert_eq!(session.batch_name, "Batch A");
    assert!(session.finalised);
    let marks: Vec<(String, Mark, bool)> = session
        .students
        .iter()
        .map(|mark| (mark.name.clone(), mark.mark, mark.corrected))
        .collect();
    assert_eq!(
        marks,
        [
            ("Generated student A1".to_owned(), Mark::Completed, false),
            ("Generated student A2".to_owned(), Mark::Joined, true)
        ]
    );
    let everyone = records.sessions(None, at(-60), at(60 * 24)).await?;
    assert_eq!(everyone.len(), 2);
    let work = records
        .work(&[first], &[session.lab_id.ok_or("lab")?])
        .await?;
    assert_eq!(work.len(), 1);
    assert_eq!(work[0].points_possible, 0);
    Ok(())
}
