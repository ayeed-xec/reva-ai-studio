use studio_db::TestDb;
use studio_notebooks::{LabShelf, RunsOn};
use studio_server::notebooks::PgLabShelf;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::TestResult;

#[tokio::test]
async fn the_notebook_shelf_opens_a_trial_for_a_day_like_a_students_lab() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let trial = Uuid::new_v4();
    let started = OffsetDateTime::from_unix_timestamp(1_799_040_600)?;
    sqlx::query("INSERT INTO labs_library_labs (id) VALUES ('DEMO_CPU-01')")
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO labs_trials (id, library_id, library_version, slug, title, runtime, \
         memory_mb, run_by, started_at) \
         VALUES ($1, 'DEMO_CPU-01', 1, 'DEMO_CPU-01', 'Sorting shapes', 'server', 2048, $2, $3)",
    )
    .bind(trial)
    .bind(Uuid::new_v4())
    .bind(started)
    .execute(pool)
    .await?;
    let shelf = PgLabShelf::new(pool.clone());

    let opened = shelf
        .open_lab(trial, started + Duration::hours(3))
        .await?
        .ok_or("the trial did not open")?;
    let later = shelf.open_lab(trial, started + Duration::days(2)).await?;
    let unknown = shelf.open_lab(Uuid::new_v4(), started).await?;

    assert_eq!(opened.files.as_str(), format!("trials/{trial}/files"));
    assert_eq!(opened.code.as_str(), "demo-cpu-01");
    assert_eq!(opened.title, "Trial: Sorting shapes");
    assert_eq!(
        opened.runs_on,
        RunsOn::Server {
            memory_mib: 2048.try_into()?
        }
    );
    assert_eq!(opened.grading_assignment, None);
    assert!(later.is_none());
    assert!(unknown.is_none());
    Ok(())
}
