use std::collections::HashMap;
use std::sync::Arc;

use studio_auth::service;
use studio_db::jobs::{ClaimedJob, JobId};
use studio_db::{DbError, store};
use studio_observability::Metrics;
use studio_plugin::{JobFailure, JobHandler, PluginState};
use time::{Duration, OffsetDateTime};
use tokio::sync::watch;

const LEASE: Duration = Duration::minutes(5);
const FIRST_RETRY: Duration = Duration::seconds(10);
const LONGEST_RETRY: Duration = Duration::minutes(15);
const SESSION_SWEEP_EVERY: Duration = Duration::hours(1);
const SESSION_SWEEP_BATCH: u32 = 500;
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobOutcome {
    Succeeded(JobId),
    Retrying { id: JobId, at: OffsetDateTime },
    Failed(JobId),
}

#[derive(Debug, thiserror::Error)]
#[error("the job runner could not use the job queue: {0}")]
pub struct RunnerError(#[from] DbError);

pub struct JobRunner {
    state: PluginState,
    metrics: Arc<Metrics>,
    handlers: HashMap<&'static str, JobHandler>,
}

impl JobRunner {
    pub fn new(state: PluginState, metrics: Arc<Metrics>, handlers: Vec<JobHandler>) -> Self {
        let handlers: HashMap<_, _> = handlers
            .into_iter()
            .map(|handler| (handler.kind(), handler))
            .collect();
        Self {
            state,
            metrics,
            handlers,
        }
    }

    pub async fn tick(&self) -> Result<Option<JobOutcome>, RunnerError> {
        let now = self.state.clock.now();
        let kinds: Vec<String> = self
            .handlers
            .values()
            .filter(|handler| {
                handler.runs_while_off() || self.state.features.owner_is_on(handler.kind())
            })
            .map(|handler| handler.kind().to_owned())
            .collect();
        let claimed =
            store::claim_job(self.state.db.pool(), &kinds, now, now.saturating_add(LEASE)).await?;
        let Some(job) = claimed else {
            return Ok(None);
        };
        self.metrics
            .observe_job_lag(std::time::Duration::try_from(now - job.run_at).unwrap_or_default());
        let result = self.attempt(&job).await;
        Ok(Some(self.settle(&job, result).await?))
    }

    pub async fn sweep_sessions(&self, last: Option<OffsetDateTime>) -> Option<OffsetDateTime> {
        let now = self.state.clock.now();
        if last.is_some_and(|last| now - last < SESSION_SWEEP_EVERY) {
            return last;
        }
        match service::delete_expired_sessions(self.state.db.pool(), now, SESSION_SWEEP_BATCH).await
        {
            Ok(0) => {}
            Ok(removed) => tracing::info!(removed, "expired sessions removed"),
            Err(error) => tracing::warn!(%error, "expired sessions could not be removed"),
        }
        Some(now)
    }

    pub async fn run(self, mut shutdown: watch::Receiver<bool>) {
        let mut swept = None;
        while !*shutdown.borrow() {
            swept = self.sweep_sessions(swept).await;
            let worked = match self.tick().await {
                Ok(outcome) => outcome.is_some(),
                Err(error) => {
                    tracing::error!(%error, "job runner tick failed");
                    false
                }
            };
            self.report_queue_depth().await;
            if !worked {
                tokio::select! {
                    () = tokio::time::sleep(POLL_INTERVAL) => {}
                    _ = shutdown.changed() => {}
                }
            }
        }
    }

    async fn attempt(&self, job: &ClaimedJob) -> Result<(), JobFailure> {
        let Some(handler) = self.handlers.get(job.kind.as_str()) else {
            return Err(JobFailure::new(format!(
                "no handler is registered for job kind {}",
                job.kind
            )));
        };
        let limit = std::time::Duration::try_from(LEASE).unwrap_or(POLL_INTERVAL);
        tokio::time::timeout(limit, handler.run(job.payload.clone(), self.state.clone()))
            .await
            .unwrap_or_else(|_| {
                Err(JobFailure::new(format!(
                    "the job did not finish within {LEASE}"
                )))
            })
    }

    async fn settle(
        &self,
        job: &ClaimedJob,
        result: Result<(), JobFailure>,
    ) -> Result<JobOutcome, RunnerError> {
        let pool = self.state.db.pool();
        let now = self.state.clock.now();
        match result {
            Ok(()) => {
                store::complete_job(pool, job.id, now).await?;
                Ok(JobOutcome::Succeeded(job.id))
            }
            Err(failure) if job.attempts < job.max_attempts => {
                let at = now.saturating_add(backoff(job.attempts));
                let message = failure.to_string();
                store::retry_job(pool, job.id, &message, at, now).await?;
                tracing::warn!(kind = %job.kind, attempt = job.attempts, %message, %at, "job failed; retrying");
                Ok(JobOutcome::Retrying { id: job.id, at })
            }
            Err(failure) => {
                let message = failure.to_string();
                store::fail_job(pool, job.id, &message, now).await?;
                tracing::error!(kind = %job.kind, attempts = job.attempts, %message, "job failed on its last attempt");
                Ok(JobOutcome::Failed(job.id))
            }
        }
    }

    async fn report_queue_depth(&self) {
        match store::queued_jobs(self.state.db.pool()).await {
            Ok(count) => self.metrics.set_queued_jobs(count),
            Err(error) => tracing::warn!(%error, "could not count queued jobs"),
        }
    }
}

pub fn backoff(attempt: u32) -> Duration {
    let doublings = attempt.saturating_sub(1).min(16);
    FIRST_RETRY
        .saturating_mul(2_i32.saturating_pow(doublings))
        .min(LONGEST_RETRY)
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::backoff;

    #[test]
    fn backoff_doubles_from_ten_seconds() {
        assert_eq!(backoff(1), Duration::seconds(10));
        assert_eq!(backoff(2), Duration::seconds(20));
        assert_eq!(backoff(4), Duration::seconds(80));
    }

    #[test]
    fn backoff_never_exceeds_fifteen_minutes() {
        assert_eq!(backoff(8), Duration::minutes(15));
        assert_eq!(backoff(u32::MAX), Duration::minutes(15));
    }
}
