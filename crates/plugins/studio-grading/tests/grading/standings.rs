use sqlx::PgPool;
use studio_db::TestDb;
use studio_grading::SubmissionStandings;
use studio_ports::live_class::{StudentProgress, WorkProgress, WorkState};
use studio_ports::roster::PersonId;
use uuid::Uuid;

use crate::support::TestResult;

async fn assignment(pool: &PgPool, with_grading: bool) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    if with_grading {
        sqlx::query(
            "INSERT INTO grading_assignments
                 (assignment_id, lab_id, title, checks_key, time_limit_seconds, points_possible,
                  cohort_id, due_at, created_at, updated_at)
             VALUES ($1, $2, 'Lab 4', 'grading/checks.py', 60, 4, $3, now() + interval '7 days', now(), now())",
        )
        .bind(id)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .execute(pool)
        .await?;
    }
    Ok(id)
}

async fn submit(
    pool: &PgPool,
    assignment: Uuid,
    student: Uuid,
    state: &str,
    points: Option<i32>,
    minutes_ago: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO grading_submissions
             (id, assignment_id, student_id, notebook_key, state, points_earned, points_possible,
              graded_at, created_at, updated_at)
         VALUES ($1, $2, $3, 'grading/notebook.ipynb', $4::grading_state, $5,
                 CASE WHEN $5::int IS NULL THEN NULL ELSE 4 END,
                 CASE WHEN $5::int IS NULL THEN NULL ELSE now() END,
                 now() - make_interval(mins => $6), now())",
    )
    .bind(Uuid::now_v7())
    .bind(assignment)
    .bind(student)
    .bind(state)
    .bind(points)
    .bind(minutes_ago)
    .execute(pool)
    .await
    .map(drop)
}

fn standing(progress: &[StudentProgress], student: Uuid) -> Option<(WorkState, u32, u32)> {
    progress
        .iter()
        .find(|found| found.student == PersonId::from_uuid(student))
        .map(|found| (found.state, found.graded, found.expected))
}

#[tokio::test]
async fn standings_follow_each_students_latest_submission_to_every_graded_lab() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let (first, second, ungraded) = (
        assignment(pool, true).await?,
        assignment(pool, true).await?,
        assignment(pool, false).await?,
    );
    let (done, retried, working, stuck, zero, silent) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    for lab in [first, second] {
        submit(pool, lab, done, "graded", Some(4), 5).await?;
    }
    submit(pool, first, retried, "timed_out", Some(0), 30).await?;
    submit(pool, first, retried, "graded", Some(3), 10).await?;
    submit(pool, second, retried, "graded", Some(4), 10).await?;
    submit(pool, first, working, "graded", Some(2), 5).await?;
    submit(pool, second, working, "queued", None, 1).await?;
    submit(pool, first, stuck, "graded", Some(4), 20).await?;
    submit(pool, second, stuck, "timed_out", Some(0), 5).await?;
    submit(pool, first, zero, "graded", Some(0), 5).await?;
    let students = [done, retried, working, stuck, zero, silent].map(PersonId::from_uuid);

    let progress = SubmissionStandings::new(pool.clone())
        .progress(&students, &[first, second, ungraded])
        .await?;

    assert_eq!(progress.len(), 6);
    assert_eq!(standing(&progress, done), Some((WorkState::Done, 2, 2)));
    assert_eq!(standing(&progress, retried), Some((WorkState::Done, 2, 2)));
    assert_eq!(
        standing(&progress, working),
        Some((WorkState::Working, 1, 2))
    );
    assert_eq!(standing(&progress, stuck), Some((WorkState::Stuck, 1, 2)));
    assert_eq!(standing(&progress, zero), Some((WorkState::Stuck, 1, 2)));
    assert_eq!(
        standing(&progress, silent),
        Some((WorkState::Working, 0, 2))
    );
    Ok(())
}

#[tokio::test]
async fn a_class_with_no_graded_lab_has_everyone_working() -> TestResult {
    let database = TestDb::new().await?;
    let student = PersonId::from_uuid(Uuid::now_v7());
    let lab = assignment(database.db().pool(), false).await?;

    let progress = SubmissionStandings::new(database.db().pool().clone())
        .progress(&[student], &[lab])
        .await?;

    assert_eq!(progress.len(), 1);
    assert_eq!(progress[0].state, WorkState::Working);
    assert_eq!(progress[0].expected, 0);
    Ok(())
}
