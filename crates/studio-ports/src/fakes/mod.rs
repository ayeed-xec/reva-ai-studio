//! In-process implementations of every port, for tests and for running the
//! host on a laptop. Each fake can be made slow or failing through its
//! [`Faults`].

mod blobs;
mod class_records;
mod datasets;
mod grading;
mod identity;
mod inference;
mod lab_hours;
mod labs;
mod live_class;
mod metrics;
mod notebooks;
mod notifier;
mod planning;
mod roster;
mod submissions;

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub use self::blobs::InMemoryBlobStore;
pub use self::class_records::InMemoryClassRecords;
pub use self::datasets::InMemoryDatasets;
pub use self::grading::{ScriptedGradingRunner, ScriptedRun};
pub use self::identity::ScriptedIdentityProvider;
pub use self::inference::ScriptedInference;
pub use self::lab_hours::InMemoryLabHours;
pub use self::labs::InMemoryLabAccess;
pub use self::live_class::{InMemoryModelUse, InMemoryWorkProgress};
pub use self::metrics::RecordedMetrics;
pub use self::notebooks::InMemoryNotebooks;
pub use self::notifier::CollectingNotifier;
pub use self::planning::FixedSeatPlanner;
pub use self::roster::InMemoryRoster;
pub use self::submissions::InMemorySubmissions;

/// Latency and failures a fake applies before answering a call.
///
/// Queued failures are used first, one per call; a failure set with
/// [`Faults::fail_every_call`] applies after the queue is empty.
///
/// ```
/// use std::time::Duration;
/// use studio_ports::blobs::BlobError;
/// use studio_ports::fakes::Faults;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// let faults = Faults::new();
/// faults.delay_each_call(Duration::from_millis(5));
/// faults.fail_next_call(BlobError::Unavailable("disk full".to_owned()));
/// assert!(faults.admit().await.is_err());
/// assert!(faults.admit().await.is_ok());
/// # }
/// ```
pub struct Faults<E> {
    plan: Mutex<FaultPlan<E>>,
}

struct FaultPlan<E> {
    latency: Duration,
    queued: VecDeque<E>,
    every_call: Option<E>,
}

impl<E: Clone> Faults<E> {
    /// No latency and no failures.
    #[must_use]
    pub fn new() -> Self {
        Self {
            plan: Mutex::new(FaultPlan {
                latency: Duration::ZERO,
                queued: VecDeque::new(),
                every_call: None,
            }),
        }
    }

    /// Waits `latency` before answering each call.
    pub fn delay_each_call(&self, latency: Duration) {
        lock(&self.plan).latency = latency;
    }

    /// Fails the next call not already failed by an earlier queued error.
    pub fn fail_next_call(&self, error: E) {
        lock(&self.plan).queued.push_back(error);
    }

    /// Fails every call until [`Faults::heal`].
    pub fn fail_every_call(&self, error: E) {
        lock(&self.plan).every_call = Some(error);
    }

    /// Removes all latency and failures.
    pub fn heal(&self) {
        let mut plan = lock(&self.plan);
        plan.latency = Duration::ZERO;
        plan.queued.clear();
        plan.every_call = None;
    }

    /// Applies the plan to one call: waits the latency, then returns the
    /// failure due for this call, if any.
    ///
    /// # Errors
    ///
    /// Returns the queued or permanent failure due for this call.
    pub async fn admit(&self) -> Result<(), E> {
        let (latency, failure) = {
            let mut plan = lock(&self.plan);
            let failure = plan.queued.pop_front().or_else(|| plan.every_call.clone());
            (plan.latency, failure)
        };
        if !latency.is_zero() {
            tokio::time::sleep(latency).await;
        }
        failure.map_or(Ok(()), Err)
    }
}

impl<E: Clone> Default for Faults<E> {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn opaque_value() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
