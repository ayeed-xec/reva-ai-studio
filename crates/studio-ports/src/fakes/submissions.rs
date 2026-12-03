use std::sync::Mutex;

use async_trait::async_trait;
use uuid::Uuid;

use super::{Faults, lock};
use crate::submissions::{StudentProgress, Submissions, SubmissionsError};

/// Submissions kept in memory, filled by [`InMemorySubmissions::record`].
///
/// ```
/// use studio_ports::fakes::InMemorySubmissions;
/// use studio_ports::submissions::{Submissions, SubmissionsError};
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// let submissions = InMemorySubmissions::new();
/// submissions.faults().fail_next_call(SubmissionsError::Unavailable("down".to_owned()));
/// assert!(submissions.progress(&[Uuid::nil()]).await.is_err());
/// assert_eq!(submissions.progress(&[Uuid::nil()]).await, Ok(Vec::new()));
/// # }
/// ```
pub struct InMemorySubmissions {
    progress: Mutex<Vec<StudentProgress>>,
    faults: Faults<SubmissionsError>,
}

impl InMemorySubmissions {
    /// No submissions.
    #[must_use]
    pub fn new() -> Self {
        Self {
            progress: Mutex::new(Vec::new()),
            faults: Faults::new(),
        }
    }

    /// Records where a student stands, replacing what was recorded for them on that lab.
    pub fn record(&self, progress: StudentProgress) {
        let mut recorded = lock(&self.progress);
        recorded.retain(|earlier| {
            (earlier.assignment, earlier.person) != (progress.assignment, progress.person)
        });
        recorded.push(progress);
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<SubmissionsError> {
        &self.faults
    }
}

impl Default for InMemorySubmissions {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Submissions for InMemorySubmissions {
    async fn progress(
        &self,
        assignments: &[Uuid],
    ) -> Result<Vec<StudentProgress>, SubmissionsError> {
        self.faults.admit().await?;
        Ok(lock(&self.progress)
            .iter()
            .filter(|progress| assignments.contains(&progress.assignment))
            .cloned()
            .collect())
    }
}
