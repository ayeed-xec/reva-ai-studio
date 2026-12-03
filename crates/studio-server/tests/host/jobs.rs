use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use studio_db::jobs::JobState;
use studio_db::store;
use studio_plugin::{IdempotencyKey, Job, JobHandler};
use studio_server::runner::{JobOutcome, JobRunner, backoff};
use time::Duration;

use crate::support::{TestResult, host};

#[derive(Serialize, Deserialize)]
struct GradeSubmission {
    submission: String,
}

impl Job for GradeSubmission {
    const KIND: &'static str = "grading.grade_submission";
}

#[derive(Serialize, Deserialize)]
struct SendReminder {
    booking: String,
}

impl Job for SendReminder {
    const KIND: &'static str = "booking.send_reminder";
    const MAX_ATTEMPTS: NonZeroU32 = NonZeroU32::MIN.saturating_add(1);
}

#[derive(Default)]
struct Attempts {
    started: AtomicU32,
    succeeded: AtomicU32,
}

fn succeeding_on_third_attempt(attempts: &Arc<Attempts>) -> JobHandler {
    let attempts = Arc::clone(attempts);
    JobHandler::new(move |_job: GradeSubmission, _state| {
        let attempts = Arc::clone(&attempts);
        async move {
            let attempt = attempts.started.fetch_add(1, Ordering::SeqCst) + 1;
            if attempt < 3 {
                return Err(format!(
                    "the grading container exited early on attempt {attempt}"
                ));
            }
            attempts.succeeded.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    })
}

#[tokio::test]
async fn a_job_that_fails_twice_succeeds_on_the_third_run_and_runs_once() -> TestResult {
    let host = host(vec![]).await?;
    let attempts = Arc::new(Attempts::default());
    let runner = JobRunner::new(
        host.state.clone(),
        host.metrics.clone(),
        vec![succeeding_on_third_attempt(&attempts)],
    );
    let key = IdempotencyKey::new("submission-81")?;
    let job = GradeSubmission {
        submission: "81".to_owned(),
    };
    let id = host.state.jobs.enqueue(&job, &key).await?;

    assert!(matches!(
        runner.tick().await?,
        Some(JobOutcome::Retrying { .. })
    ));
    assert_eq!(runner.tick().await?, None);
    host.clock.advance(backoff(1));
    assert!(matches!(
        runner.tick().await?,
        Some(JobOutcome::Retrying { .. })
    ));
    host.clock.advance(backoff(2));
    assert_eq!(runner.tick().await?, Some(JobOutcome::Succeeded(id)));

    assert_eq!(host.state.jobs.enqueue(&job, &key).await?, id);
    host.clock.advance(Duration::hours(1));
    assert_eq!(runner.tick().await?, None);

    assert_eq!(attempts.started.load(Ordering::SeqCst), 3);
    assert_eq!(attempts.succeeded.load(Ordering::SeqCst), 1);
    let record = store::job(host.pool(), id)
        .await?
        .ok_or("the job row is missing")?;
    assert_eq!(record.state, JobState::Succeeded);
    assert_eq!(record.attempts, 3);
    Ok(())
}

#[tokio::test]
async fn the_runner_removes_expired_sessions_at_most_once_an_hour() -> TestResult {
    let host = host(vec![]).await?;
    let runner = JobRunner::new(host.state.clone(), host.metrics.clone(), vec![]);
    let user = uuid::Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, 'Fixture Person')")
        .bind(user)
        .execute(host.pool())
        .await?;
    let insert = "INSERT INTO sessions (token_hash, user_id, expires_at)
                  VALUES (sha256(convert_to($1, 'UTF8')), $2, $3)";
    let now = host.state.clock.now();
    for (name, at) in [
        ("old", now - Duration::minutes(1)),
        ("live", now + Duration::days(1)),
    ] {
        sqlx::query(insert)
            .bind(name)
            .bind(user)
            .bind(at)
            .execute(host.pool())
            .await?;
    }

    let first = runner.sweep_sessions(None).await;

    assert_eq!(first, Some(now));
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(host.pool())
        .await?;
    assert_eq!(left, 1);
    sqlx::query(insert)
        .bind("later")
        .bind(user)
        .bind(now - Duration::seconds(1))
        .execute(host.pool())
        .await?;
    assert_eq!(runner.sweep_sessions(first).await, first);
    let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(host.pool())
        .await?;
    assert_eq!(waiting, 2);
    host.clock.advance(Duration::hours(1));
    assert!(runner.sweep_sessions(first).await > first);
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(host.pool())
        .await?;
    assert_eq!(after, 1);
    Ok(())
}

#[tokio::test]
async fn a_job_is_recorded_as_failed_after_its_last_attempt() -> TestResult {
    let host = host(vec![]).await?;
    let runner = JobRunner::new(
        host.state.clone(),
        host.metrics.clone(),
        vec![JobHandler::new(|_job: SendReminder, _state| async {
            Err("the mail server refused the message")
        })],
    );
    let id = host
        .state
        .jobs
        .enqueue(
            &SendReminder {
                booking: "b-7".to_owned(),
            },
            &IdempotencyKey::new("reminder-b-7")?,
        )
        .await?;

    runner.tick().await?;
    host.clock.advance(backoff(1));
    let last = runner.tick().await?;

    assert_eq!(last, Some(JobOutcome::Failed(id)));
    let record = store::job(host.pool(), id)
        .await?
        .ok_or("the job row is missing")?;
    assert_eq!(record.state, JobState::Failed);
    assert_eq!(
        record.last_error.as_deref(),
        Some("the mail server refused the message")
    );
    Ok(())
}

#[tokio::test]
async fn a_job_is_not_run_before_it_is_due_again() -> TestResult {
    let host = host(vec![]).await?;
    let attempts = Arc::new(Attempts::default());
    let runner = JobRunner::new(
        host.state.clone(),
        host.metrics.clone(),
        vec![succeeding_on_third_attempt(&attempts)],
    );
    host.state
        .jobs
        .enqueue(
            &GradeSubmission {
                submission: "82".to_owned(),
            },
            &IdempotencyKey::new("submission-82")?,
        )
        .await?;

    runner.tick().await?;
    host.clock.advance(backoff(1) - Duration::seconds(1));

    assert_eq!(runner.tick().await?, None);
    assert_eq!(attempts.started.load(Ordering::SeqCst), 1);
    Ok(())
}
