use sqlx::PgPool;
use studio_db::{MIGRATOR, TestDb};
use uuid::Uuid;

use crate::support::TestResult;

const BEFORE_BATCH_TEAMS: i64 = 13;

async fn batch_teachers(pool: &PgPool) -> Result<Vec<(Uuid, Uuid, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT role_assignments.user_id, role_assignments.scope_id, role_assignments.source::text
         FROM role_assignments
         JOIN roles ON roles.id = role_assignments.role_id
         WHERE roles.key = 'batch_teacher' AND role_assignments.scope = 'batch'",
    )
    .fetch_all(pool)
    .await
}

#[tokio::test]
async fn batch_faculty_become_batch_teachers_and_back() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    MIGRATOR.undo(pool, BEFORE_BATCH_TEAMS).await?;
    let (faculty, batch) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, 'Asha Rao')")
        .bind(faculty)
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO people_cohorts (id, name, programme, year_of_study) VALUES ($1, 'Batch 3', 'CSE AIML', 3)",
    )
    .bind(batch)
    .execute(pool)
    .await?;
    sqlx::query("INSERT INTO people_cohort_faculty (cohort_id, faculty_id) VALUES ($1, $2)")
        .bind(batch)
        .bind(faculty)
        .execute(pool)
        .await?;

    MIGRATOR.run(pool).await?;
    let moved = batch_teachers(pool).await?;
    sqlx::query("UPDATE people_cohorts SET programme = NULL WHERE id = $1")
        .bind(batch)
        .execute(pool)
        .await?;
    MIGRATOR.undo(pool, BEFORE_BATCH_TEAMS).await?;
    let restored: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT cohort_id, faculty_id FROM people_cohort_faculty")
            .fetch_all(pool)
            .await?;
    let programme: String = sqlx::query_scalar("SELECT programme FROM people_cohorts")
        .fetch_one(pool)
        .await?;

    assert_eq!(moved, [(faculty, batch, "admin".to_owned())]);
    assert_eq!(restored, [(batch, faculty)]);
    assert_eq!(batch_teachers(pool).await?, []);
    assert_eq!(programme, "Not set");
    Ok(())
}
