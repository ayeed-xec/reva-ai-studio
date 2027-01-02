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

async fn queue_submissions(host: &crate::support::Host, count: u32) -> TestResult {
    for number in 0..count {
        host.state
            .jobs
            .enqueue(
                &GradeSubmission {
                    submission: number.to_string(),
                },
                &IdempotencyKey::new(format!("submission-{number}"))?,
            )
            .await?;
    }
    Ok(())
}

async fn until(done: impl Fn() -> bool) -> TestResult {
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while !done() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await?;
    Ok(())
}

#[tokio::test]
async fn a_job_kind_that_allows_it_runs_side_by_side_and_never_holds_up_other_kinds() -> TestResult
{
    let host = host(vec![]).await?;
    let attempts = Arc::new(Attempts::default());
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let grading = {
        let (attempts, gate) = (Arc::clone(&attempts), Arc::clone(&gate));
        JobHandler::new(move |_job: GradeSubmission, _state| {
            let (attempts, gate) = (Arc::clone(&attempts), Arc::clone(&gate));
            async move {
                attempts.started.fetch_add(1, Ordering::SeqCst);
                let _place = gate.acquire().await.map_err(|error| error.to_string())?;
                attempts.succeeded.fetch_add(1, Ordering::SeqCst);
                Ok::<(), String>(())
            }
        })
        .at_most(NonZeroU32::MIN.saturating_add(2))
    };
    let reminded = Arc::new(AtomicU32::new(0));
    let reminding = {
        let reminded = Arc::clone(&reminded);
        JobHandler::new(move |_job: SendReminder, _state| {
            reminded.fetch_add(1, Ordering::SeqCst);
            async { Ok::<(), String>(()) }
        })
    };
    queue_submissions(&host, 5).await?;
    host.state
        .jobs
        .enqueue(
            &SendReminder {
                booking: "b-8".to_owned(),
            },
            &IdempotencyKey::new("reminder-b-8")?,
        )
        .await?;
    let runner = JobRunner::new(
        host.state.clone(),
        host.metrics.clone(),
        vec![grading, reminding],
    );
    let (stop, stopping) = tokio::sync::watch::channel(false);
    let running = tokio::spawn(runner.run(stopping));

    until(|| attempts.started.load(Ordering::SeqCst) == 3 && reminded.load(Ordering::SeqCst) == 1)
        .await?;
    tokio::time::sleep(std::time::Duration::from_millis(1_500)).await;
    assert_eq!(attempts.started.load(Ordering::SeqCst), 3);
    assert_eq!(attempts.succeeded.load(Ordering::SeqCst), 0);

    gate.add_permits(5);
    until(|| attempts.succeeded.load(Ordering::SeqCst) == 5).await?;
    stop.send_replace(true);
    running.await?;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE state <> 'succeeded'")
        .fetch_one(host.pool())
        .await?;
    assert_eq!(left, 0);
    Ok(())
}

#[tokio::test]
async fn a_fault_in_one_job_is_recorded_and_the_runner_carries_on() -> TestResult {
    let host = host(vec![]).await?;
    let runner = JobRunner::new(
        host.state.clone(),
        host.metrics.clone(),
        vec![JobHandler::new(|job: GradeSubmission, _state| async move {
            let marks: [u32; 1] = [1];
            let index: usize = job.submission.parse().unwrap_or(0);
            if marks[index] == 1 {
                Ok(())
            } else {
                Err("no mark")
            }
        })],
    );
    queue_submissions(&host, 2).await?;

    let first = runner.tick().await?;
    let second = runner.tick().await?;

    let outcomes = [first, second];
    assert!(
        outcomes
            .iter()
            .any(|outcome| matches!(outcome, Some(JobOutcome::Succeeded(_))))
    );
    assert!(
        outcomes
            .iter()
            .any(|outcome| matches!(outcome, Some(JobOutcome::Retrying { .. })))
    );
    Ok(())
}

#[tokio::test]
async fn a_job_stopped_on_its_last_attempt_is_given_up_and_its_owner_told() -> TestResult {
    let host = host(vec![]).await?;
    let ran = Arc::new(AtomicU32::new(0));
    let told = Arc::new(AtomicU32::new(0));
    let handler = {
        let (ran, told) = (Arc::clone(&ran), Arc::clone(&told));
        JobHandler::new(move |_job: SendReminder, _state| {
            ran.fetch_add(1, Ordering::SeqCst);
            async { Ok::<(), String>(()) }
        })
        .on_last_failure(move |_job: SendReminder, _state| {
            let turn = told.fetch_add(1, Ordering::SeqCst);
            async move {
                if turn == 0 {
                    Err("the database was busy")
                } else {
                    Ok(())
                }
            }
        })
    };
    let runner = JobRunner::new(host.state.clone(), host.metrics.clone(), vec![handler]);
    let id = host
        .state
        .jobs
        .enqueue(
            &SendReminder {
                booking: "b-9".to_owned(),
            },
            &IdempotencyKey::new("reminder-b-9")?,
        )
        .await?;
    sqlx::query("UPDATE jobs SET state = 'running', attempts = max_attempts, locked_until = $1")
        .bind(host.state.clock.now() - Duration::minutes(1))
        .execute(host.pool())
        .await?;

    assert!(matches!(
        runner.tick().await?,
        Some(JobOutcome::Retrying { .. })
    ));
    host.clock.advance(Duration::minutes(15));
    assert_eq!(runner.tick().await?, Some(JobOutcome::Failed(id)));

    assert_eq!(ran.load(Ordering::SeqCst), 0);
    assert_eq!(told.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn a_job_whose_owner_can_never_be_told_is_failed_after_a_few_tries() -> TestResult {
    let host = host(vec![]).await?;
    let told = Arc::new(AtomicU32::new(0));
    let handler = {
        let told = Arc::clone(&told);
        JobHandler::new(|_job: SendReminder, _state| async { Ok::<(), String>(()) })
            .on_last_failure(move |_job: SendReminder, _state| {
                told.fetch_add(1, Ordering::SeqCst);
                async { Err("the booking is gone") }
            })
    };
    let runner = JobRunner::new(host.state.clone(), host.metrics.clone(), vec![handler]);
    let id = host
        .state
        .jobs
        .enqueue(
            &SendReminder {
                booking: "b-10".to_owned(),
            },
            &IdempotencyKey::new("reminder-b-10")?,
        )
        .await?;
    sqlx::query("UPDATE jobs SET state = 'running', attempts = max_attempts, locked_until = $1")
        .bind(host.state.clock.now() - Duration::minutes(1))
        .execute(host.pool())
        .await?;

    let mut last = None;
    for _ in 0..6 {
        last = runner.tick().await?;
        if last == Some(JobOutcome::Failed(id)) {
            break;
        }
        host.clock.advance(Duration::minutes(15));
    }

    assert_eq!(last, Some(JobOutcome::Failed(id)));
    assert_eq!(told.load(Ordering::SeqCst), 4);
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Sweep {}

impl Job for Sweep {
    const KIND: &'static str = "booking.sweep";
}

#[tokio::test]
async fn a_job_marked_every_minute_is_queued_by_the_runner_once_a_minute() -> TestResult {
    let host = host(vec![]).await?;
    let runner = JobRunner::new(
        host.state.clone(),
        host.metrics.clone(),
        vec![
            JobHandler::new(|_: Sweep, _state| async { Err::<(), _>("unreachable") })
                .every_minute(),
        ],
    );

    let first = runner.queue_recurring(None).await;
    let same_minute = runner.queue_recurring(first).await;
    let after_a_restart = runner.queue_recurring(None).await;
    let failed = runner.tick().await?;
    let nothing_left = runner.tick().await?;
    host.clock.advance(Duration::minutes(1));
    runner.queue_recurring(after_a_restart).await;
    host.clock.advance(Duration::minutes(1));
    runner.queue_recurring(None).await;
    let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE state = 'queued'")
        .fetch_one(host.pool())
        .await?;
    runner.tick().await?;
    host.clock.advance(Duration::days(2));
    runner.queue_recurring(None).await;
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs")
        .fetch_one(host.pool())
        .await?;

    assert_eq!(first, same_minute);
    assert!(matches!(failed, Some(JobOutcome::Failed(_))));
    assert_eq!(nothing_left, None);
    assert_eq!(waiting, 1);
    assert_eq!(kept, 1);
    Ok(())
}
