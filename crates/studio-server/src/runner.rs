use std::collections::HashMap;
use std::convert::Infallible;
use std::num::NonZeroU32;
use std::sync::Arc;

use studio_auth::service;
use studio_db::jobs::{ClaimedJob, JobId, NewJob};
use studio_db::{DbError, store};
use studio_observability::Metrics;
use studio_plugin::{JobFailure, JobHandler, PluginState};
use time::{Duration, OffsetDateTime};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::task::JoinSet;

const LEASE: Duration = Duration::minutes(5);
const LEASE_RENEWAL: std::time::Duration = std::time::Duration::from_secs(60);
const FIRST_RETRY: Duration = Duration::seconds(10);
const LONGEST_RETRY: Duration = Duration::minutes(15);
const GIVE_UP_TRIES: u32 = 4;
const SESSION_SWEEP_EVERY: Duration = Duration::hours(1);
const SESSION_SWEEP_BATCH: u32 = 500;
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);
const RECURRING_KEPT: Duration = Duration::days(1);
const KINDS_AT_ONCE: usize = 4;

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

struct Lanes {
    single: Arc<Semaphore>,
    kinds: HashMap<&'static str, (bool, Arc<Semaphore>)>,
}

impl Lanes {
    fn new(handlers: &HashMap<&'static str, JobHandler>) -> Self {
        Self {
            single: Arc::new(Semaphore::new(KINDS_AT_ONCE)),
            kinds: handlers
                .values()
                .map(|handler| {
                    let at_once = usize::try_from(handler.at_once().get()).unwrap_or(1);
                    let lane = (at_once == 1, Arc::new(Semaphore::new(at_once)));
                    (handler.kind(), lane)
                })
                .collect(),
        }
    }

    fn has_room(&self, kind: &str) -> bool {
        self.kinds.get(kind).is_some_and(|(single, lane)| {
            lane.available_permits() > 0 && (!single || self.single.available_permits() > 0)
        })
    }

    fn enter(&self, kind: &str) -> Vec<OwnedSemaphorePermit> {
        let Some((single, lane)) = self.kinds.get(kind) else {
            return Vec::new();
        };
        let shared = single.then_some(&self.single);
        std::iter::once(lane)
            .chain(shared)
            .filter_map(|lane| Arc::clone(lane).try_acquire_owned().ok())
            .collect()
    }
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
        match self.claim(|_| true).await? {
            Some(job) => Ok(Some(self.perform(&job).await?)),
            None => Ok(None),
        }
    }

    async fn claim(
        &self,
        has_room: impl Fn(&str) -> bool,
    ) -> Result<Option<ClaimedJob>, RunnerError> {
        let now = self.state.clock.now();
        let kinds: Vec<String> = self
            .handlers
            .values()
            .filter(|handler| {
                has_room(handler.kind())
                    && (handler.runs_while_off() || self.state.features.owner_is_on(handler.kind()))
            })
            .map(|handler| handler.kind().to_owned())
            .collect();
        if kinds.is_empty() {
            return Ok(None);
        }
        let claimed =
            store::claim_job(self.state.db.pool(), &kinds, now, now.saturating_add(LEASE)).await?;
        if let Some(job) = &claimed {
            self.metrics.observe_job_lag(
                std::time::Duration::try_from(now - job.run_at).unwrap_or_default(),
            );
        }
        Ok(claimed)
    }

    async fn perform(&self, job: &ClaimedJob) -> Result<JobOutcome, RunnerError> {
        let result = if job.attempts > job.max_attempts {
            Err(JobFailure::new(
                "the studio stopped while the job was on its last attempt",
            ))
        } else {
            self.attempt(job).await
        };
        self.settle(job, result).await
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

    pub async fn queue_recurring(&self, last: Option<i64>) -> Option<i64> {
        let now = self.state.clock.now();
        let minute = now.unix_timestamp().div_euclid(60);
        if last == Some(minute) {
            return last;
        }
        let key = format!("minute-{minute}");
        let payload = serde_json::json!({});
        let mut queued = Some(minute);
        for handler in self.handlers.values().filter(|handler| {
            handler.runs_every_minute()
                && (handler.runs_while_off() || self.state.features.owner_is_on(handler.kind()))
        }) {
            let job = NewJob {
                id: JobId::generate(),
                kind: handler.kind(),
                idempotency_key: &key,
                payload: &payload,
                max_attempts: NonZeroU32::MIN,
                run_at: now,
            };
            if let Err(error) =
                store::enqueue_recurring_job(self.state.db.pool(), &job, now - RECURRING_KEPT).await
            {
                tracing::error!(%error, kind = handler.kind(), "a job that runs every minute could not be queued");
                queued = last;
            }
        }
        queued
    }

    pub async fn run(self, mut shutdown: watch::Receiver<bool>) {
        let runner = Arc::new(self);
        let lanes = Lanes::new(&runner.handlers);
        let mut running = JoinSet::new();
        let mut swept = None;
        let mut queued = None;
        while !*shutdown.borrow() {
            swept = runner.sweep_sessions(swept).await;
            queued = runner.queue_recurring(queued).await;
            while running.try_join_next().is_some() {}
            let claimed = runner
                .claim(|kind| lanes.has_room(kind))
                .await
                .unwrap_or_else(|error| {
                    tracing::error!(%error, "the next job could not be claimed");
                    None
                });
            runner.report_queue_depth().await;
            if let Some(job) = claimed {
                let places = lanes.enter(&job.kind);
                let runner = Arc::clone(&runner);
                running.spawn(async move {
                    if let Err(error) = runner.perform(&job).await {
                        tracing::error!(%error, kind = %job.kind, "a job's result could not be stored");
                    }
                    drop(places);
                });
                continue;
            }
            tokio::select! {
                () = tokio::time::sleep(POLL_INTERVAL) => {}
                Some(_) = running.join_next() => {}
                _ = shutdown.changed() => {}
            }
        }
        while running.join_next().await.is_some() {}
    }

    async fn attempt(&self, job: &ClaimedJob) -> Result<(), JobFailure> {
        let Some(handler) = self.handlers.get(job.kind.as_str()) else {
            return Err(JobFailure::new(format!(
                "no handler is registered for job kind {}",
                job.kind
            )));
        };
        let limit = handler.time_limit();
        let work =
            tokio::time::timeout(limit, handler.run(job.payload.clone(), self.state.clone()));
        tokio::select! {
            finished = work => finished.unwrap_or_else(|_| {
                Err(JobFailure::new(format!(
                    "the job did not finish within {} seconds",
                    limit.as_secs()
                )))
            }),
            never = self.keep_lease(job.id) => match never {},
        }
    }

    async fn keep_lease(&self, id: JobId) -> Infallible {
        loop {
            tokio::time::sleep(LEASE_RENEWAL).await;
            let until = self.state.clock.now().saturating_add(LEASE);
            if let Err(error) = store::renew_job_lease(self.state.db.pool(), id, until).await {
                tracing::warn!(%error, "a running job's lease could not be renewed");
            }
        }
    }

    async fn give_up(&self, job: &ClaimedJob) -> Result<(), JobFailure> {
        match self.handlers.get(job.kind.as_str()) {
            Some(handler) => {
                let told = handler.give_up(job.payload.clone(), self.state.clone());
                tokio::time::timeout(handler.time_limit(), told)
                    .await
                    .unwrap_or_else(|_| Err(JobFailure::new("giving up did not finish in time")))
            }
            None => Ok(()),
        }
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
                let message = storable(&failure);
                store::retry_job(pool, job.id, &message, at, now).await?;
                tracing::warn!(kind = %job.kind, attempt = job.attempts, %message, %at, "job failed; retrying");
                Ok(JobOutcome::Retrying { id: job.id, at })
            }
            Err(failure) => {
                let message = storable(&failure);
                let told = self.give_up(job).await;
                let tries_left = job.attempts.saturating_sub(job.max_attempts) < GIVE_UP_TRIES;
                if let (Err(error), true) = (&told, tries_left) {
                    let at = now.saturating_add(LONGEST_RETRY);
                    tracing::error!(kind = %job.kind, %message, %error, %at, "a failed job's owner could not be told; trying again");
                    store::retry_job(pool, job.id, &message, at, now).await?;
                    return Ok(JobOutcome::Retrying { id: job.id, at });
                }
                if let Err(error) = told {
                    tracing::error!(kind = %job.kind, %error, "a failed job's owner could not be told; giving up");
                }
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

fn storable(failure: &JobFailure) -> String {
    failure.to_string().replace('\0', "")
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
