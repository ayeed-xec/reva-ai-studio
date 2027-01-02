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
#[tokio::test]
async fn the_notebook_shelf_opens_a_published_lab_from_the_folder_its_files_were_uploaded_to()
-> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let (lab, batch) = (Uuid::now_v7(), Uuid::now_v7());
    let opens = OffsetDateTime::from_unix_timestamp(1_799_040_600)?;
    let mut work = pool.begin().await?;
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *work)
        .await?;
    sqlx::query("INSERT INTO labs_labs (id, slug, title, summary, created_by) VALUES ($1, 'E2E1', 'Mean of a list', '', $1)")
        .bind(lab)
        .execute(&mut *work)
        .await?;
    sqlx::query(
        "INSERT INTO labs_versions (lab_id, number, rung, runtime, input_tokens, output_tokens) \
         VALUES ($1, 1, 'cpu_only', 'browser', 1, 1)",
    )
    .bind(lab)
    .execute(&mut *work)
    .await?;
    sqlx::query(
        "INSERT INTO labs_assignments (id, lab_id, version, cohort_id, capacity, opens_at, due_at, published_by) \
         VALUES ($1, $2, 1, $3, 'ready', $4, $4 + interval '7 days', $2)",
    )
    .bind(Uuid::now_v7())
    .bind(lab)
    .bind(batch)
    .bind(opens)
    .execute(&mut *work)
    .await?;
    work.commit().await?;

    let opened = PgLabShelf::new(pool.clone())
        .open_lab(lab, opens + Duration::hours(1))
        .await?
        .ok_or("the published lab did not open")?;

    assert_eq!(opened.files.as_str(), format!("labs/{}/v1", lab.simple()));
    assert_eq!(opened.runs_on, RunsOn::Browser);
    Ok(())
}

#[tokio::test]
async fn a_student_opens_the_version_their_own_batch_was_given() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let (lab, mine, other, late) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let opens = OffsetDateTime::from_unix_timestamp(1_799_040_600)?;
    let mut work = pool.begin().await?;
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *work)
        .await?;
    sqlx::query("INSERT INTO labs_labs (id, slug, title, summary, created_by) VALUES ($1, 'E2E1', 'Mean of a list', '', $1)")
        .bind(lab)
        .execute(&mut *work)
        .await?;
    for (version, batch, days) in [(1, mine, 0), (2, other, 1), (3, late, 9)] {
        sqlx::query(
            "INSERT INTO labs_versions (lab_id, number, rung, runtime, input_tokens, output_tokens) \
             VALUES ($1, $2, 'cpu_only', 'browser', 1, 1)",
        )
        .bind(lab)
        .bind(version)
        .execute(&mut *work)
        .await?;
        sqlx::query(
            "INSERT INTO labs_assignments (id, lab_id, version, cohort_id, capacity, opens_at, due_at, published_by) \
             VALUES ($3, $1, $2, $3, 'ready', $4, $4 + interval '7 days', $1)",
        )
        .bind(lab)
        .bind(version)
        .bind(batch)
        .bind(opens + Duration::days(days))
        .execute(&mut *work)
        .await?;
        sqlx::query(
            "INSERT INTO grading_assignments (assignment_id, lab_id, cohort_id, due_at, title, \
             checks_key, time_limit_seconds, points_possible, created_at, updated_at) \
             VALUES ($2, $1, $2, $3, 'Mean of a list', 'checks.py', 60, 1, $3, $3)",
        )
        .bind(lab)
        .bind(batch)
        .bind(opens + Duration::days(days + 7))
        .execute(&mut *work)
        .await?;
    }
    work.commit().await?;
    let shelf = PgLabShelf::new(pool.clone());
    let now = opens + Duration::days(2);

    let own = shelf
        .open_lab_for(lab, &[mine], now)
        .await?
        .ok_or("the student's lab did not open")?;
    let early = shelf.open_lab_for(lab, &[late], now).await?;
    let staff = shelf
        .open_lab_for(lab, &[], now)
        .await?
        .ok_or("staff could not open the lab")?;

    assert_eq!(own.files.as_str(), format!("labs/{}/v1", lab.simple()));
    assert_eq!(own.grading_assignment, Some(mine));
    assert!(early.is_none());
    assert_eq!(staff.grading_assignment, Some(other));
    Ok(())
}
