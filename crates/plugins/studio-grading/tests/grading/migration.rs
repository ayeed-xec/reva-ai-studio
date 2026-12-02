use sqlx::PgPool;
use studio_db::{MIGRATOR, TestDb};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::support::TestResult;

const BEFORE_GRADING_SCOPE: i64 = 19;

async fn faculty_reviews(pool: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM role_permissions JOIN roles ON roles.id = role_permissions.role_id
                        WHERE roles.key = 'faculty' AND role_permissions.permission = 'grading.review')",
    )
    .fetch_one(pool)
    .await
}

#[tokio::test]
async fn grading_takes_batch_and_due_date_from_the_publication_and_back() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    MIGRATOR.undo(pool, BEFORE_GRADING_SCOPE).await?;
    let (assignment, lab, batch) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let due = OffsetDateTime::from_unix_timestamp(1_796_720_400)?;
    let mut publishing = pool.begin().await?;
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *publishing)
        .await?;
    sqlx::query(
        "INSERT INTO labs_assignments (id, lab_id, version, cohort_id, capacity, opens_at, due_at, published_by)
         VALUES ($1, $2, 1, $3, 'ready', $4 - interval '7 days', $4, $2)",
    )
    .bind(assignment)
    .bind(lab)
    .bind(batch)
    .bind(due)
    .execute(&mut *publishing)
    .await?;
    publishing.commit().await?;
    sqlx::query(
        "INSERT INTO grading_assignments
             (assignment_id, lab_id, title, checks_key, time_limit_seconds, points_possible, created_at, updated_at)
         VALUES ($1, $2, 'Lab 4', 'grading/checks.py', 60, 3, now(), now())",
    )
    .bind(assignment)
    .bind(lab)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO grading_submissions (id, assignment_id, student_id, notebook_key, state, created_at, updated_at)
         VALUES ($1, $2, $3, 'k', 'queued', $4 + interval '1 hour', now()),
                ($5, $2, $6, 'k', 'queued', $4 - interval '1 hour', now())",
    )
    .bind(Uuid::now_v7())
    .bind(assignment)
    .bind(Uuid::now_v7())
    .bind(due)
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .execute(pool)
    .await?;

    MIGRATOR.run(pool).await?;
    let (cohort, due_at): (Uuid, OffsetDateTime) =
        sqlx::query_as("SELECT cohort_id, due_at FROM grading_assignments")
            .fetch_one(pool)
            .await?;
    let late: Vec<bool> = sqlx::query_scalar("SELECT late FROM grading_submissions ORDER BY late")
        .fetch_all(pool)
        .await?;
    let reviews_after = faculty_reviews(pool).await?;
    MIGRATOR.undo(pool, BEFORE_GRADING_SCOPE).await?;
    let reviews_before = faculty_reviews(pool).await?;
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM grading_submissions")
        .fetch_one(pool)
        .await?;

    assert_eq!((cohort, due_at), (batch, due));
    assert_eq!(late, [false, true]);
    assert!(!reviews_after);
    assert!(reviews_before);
    assert_eq!(kept, 2);
    Ok(())
}
