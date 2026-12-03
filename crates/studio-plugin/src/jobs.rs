use std::fmt::Display;
use std::future::Future;
use std::num::NonZeroU32;
use std::sync::Arc;

use futures::future::BoxFuture;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use studio_db::jobs::{JobId, NewJob};
use studio_db::{Db, DbError, store};

use crate::{Clock, PluginState};

const MAX_KEY_LENGTH: usize = 200;

type Run =
    Arc<dyn Fn(Value, PluginState) -> BoxFuture<'static, Result<(), JobFailure>> + Send + Sync>;

/// Background work that a plugin enqueues and the job runner performs, retrying with backoff.
///
/// ```
/// use serde::{Deserialize, Serialize};
/// use studio_plugin::Job;
///
/// #[derive(Serialize, Deserialize)]
/// struct WarmModel {
///     class_slot: String,
/// }
///
/// impl Job for WarmModel {
///     const KIND: &'static str = "gateway.warm_model";
/// }
///
/// assert_eq!(WarmModel::MAX_ATTEMPTS.get(), 5);
/// ```
pub trait Job: Serialize + DeserializeOwned + Send + 'static {
    /// The kind stored with each job, `<plugin id>.<verb>`.
    const KIND: &'static str;

    /// How many times the runner tries the job before recording it as failed. Five by default.
    const MAX_ATTEMPTS: NonZeroU32 = NonZeroU32::MIN.saturating_add(4);
}

/// The key that makes enqueuing a job idempotent: a second job of the same kind with the same
/// key is not created.
///
/// ```
/// use studio_plugin::IdempotencyKey;
///
/// assert!(IdempotencyKey::new("class-slot-42").is_ok());
/// assert!(IdempotencyKey::new("").is_err());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdempotencyKey(String);

impl IdempotencyKey {
    /// A key of 1 to 200 characters.
    pub fn new(key: impl Into<String>) -> Result<Self, InvalidIdempotencyKey> {
        let key = key.into();
        if key.is_empty() || key.chars().count() > MAX_KEY_LENGTH {
            return Err(InvalidIdempotencyKey);
        }
        Ok(Self(key))
    }

    /// The key as stored.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A key that is empty or longer than 200 characters.
///
/// ```
/// use studio_plugin::IdempotencyKey;
///
/// let error = IdempotencyKey::new("").err();
///
/// assert_eq!(
///     error.map(|error| error.to_string()).as_deref(),
///     Some("an idempotency key must be 1 to 200 characters long"),
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("an idempotency key must be 1 to 200 characters long")]
pub struct InvalidIdempotencyKey;

/// Why a job could not be enqueued.
///
/// ```
/// use studio_plugin::JobQueueError;
///
/// fn explain(error: &JobQueueError) -> String {
///     error.to_string()
/// }
/// ```
#[derive(Debug, thiserror::Error)]
pub enum JobQueueError {
    /// The job's payload could not be turned into JSON.
    #[error("job {kind} could not be encoded as JSON: {source}")]
    Encode {
        /// The job kind.
        kind: &'static str,
        /// The encoding error.
        source: serde_json::Error,
    },
    /// The job could not be stored.
    #[error("job could not be stored: {0}")]
    Store(#[from] DbError),
}

/// Why one attempt at a job failed, as recorded on the job.
///
/// ```
/// use studio_plugin::JobFailure;
///
/// let failure = JobFailure::new("the router answered 503");
///
/// assert_eq!(failure.to_string(), "the router answered 503");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct JobFailure(String);

impl JobFailure {
    /// A failure with the given explanation.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// Performs one kind of [`Job`].
///
/// ```
/// use serde::{Deserialize, Serialize};
/// use studio_plugin::{Job, JobHandler};
///
/// #[derive(Serialize, Deserialize)]
/// struct WarmModel {
///     class_slot: String,
/// }
///
/// impl Job for WarmModel {
///     const KIND: &'static str = "gateway.warm_model";
/// }
///
/// let handler = JobHandler::new(|job: WarmModel, _state| async move {
///     if job.class_slot.is_empty() {
///         Err("the job names no class slot")
///     } else {
///         Ok(())
///     }
/// });
///
/// assert_eq!(handler.kind(), "gateway.warm_model");
/// ```
#[derive(Clone)]
pub struct JobHandler {
    kind: &'static str,
    run: Run,
    while_off: bool,
}

impl JobHandler {
    /// Runs `handler` for every job of kind `J::KIND`. An `Err` schedules a retry.
    pub fn new<J, F, Fut, E>(handler: F) -> Self
    where
        J: Job,
        F: Fn(J, PluginState) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), E>> + Send + 'static,
        E: Display,
    {
        let handler = Arc::new(handler);
        let run: Run = Arc::new(move |payload, state| {
            let handler = Arc::clone(&handler);
            Box::pin(async move {
                let job = serde_json::from_value::<J>(payload).map_err(|error| {
                    JobFailure::new(format!(
                        "the stored payload does not match job {}: {error}",
                        J::KIND
                    ))
                })?;
                handler(job, state)
                    .await
                    .map_err(|error| JobFailure::new(error.to_string()))
            })
        });
        Self {
            kind: J::KIND,
            run,
            while_off: false,
        }
    }

    #[must_use]
    pub fn also_while_off(mut self) -> Self {
        self.while_off = true;
        self
    }

    pub fn runs_while_off(&self) -> bool {
        self.while_off
    }

    /// The job kind this handler performs.
    pub fn kind(&self) -> &'static str {
        self.kind
    }

    /// Performs one attempt at a job with the stored `payload`.
    pub fn run(
        &self,
        payload: Value,
        state: PluginState,
    ) -> BoxFuture<'static, Result<(), JobFailure>> {
        (self.run)(payload, state)
    }
}

/// The durable job queue, backed by Postgres.
///
/// ```no_run
/// use serde::{Deserialize, Serialize};
/// use studio_plugin::{IdempotencyKey, Job, PluginState};
///
/// #[derive(Serialize, Deserialize)]
/// struct WarmModel {
///     class_slot: String,
/// }
///
/// impl Job for WarmModel {
///     const KIND: &'static str = "gateway.warm_model";
/// }
///
/// async fn reserve(state: &PluginState) -> Result<(), Box<dyn std::error::Error>> {
///     let key = IdempotencyKey::new("class-slot-42")?;
///     state.jobs.enqueue(&WarmModel { class_slot: "42".to_owned() }, &key).await?;
///     Ok(())
/// }
/// ```
#[derive(Clone)]
pub struct JobQueue {
    db: Db,
    clock: Arc<dyn Clock>,
}

impl JobQueue {
    /// A queue that stores jobs in `db`, due from `clock`'s current time.
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    /// Enqueues `job` to run now. Enqueuing again with the same key returns the first job's id.
    pub async fn enqueue<J: Job>(
        &self,
        job: &J,
        key: &IdempotencyKey,
    ) -> Result<JobId, JobQueueError> {
        let payload = serde_json::to_value(job).map_err(|source| JobQueueError::Encode {
            kind: J::KIND,
            source,
        })?;
        let new_job = NewJob {
            id: JobId::generate(),
            kind: J::KIND,
            idempotency_key: key.as_str(),
            payload: &payload,
            max_attempts: J::MAX_ATTEMPTS,
            run_at: self.clock.now(),
        };
        Ok(store::enqueue_job(self.db.pool(), &new_job).await?)
    }
}
