use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::sync::Mutex;

use async_trait::async_trait;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Faults, lock};
use crate::live_class::{
    ClassModelUse, LiveClassError, ModelUse, PersonUse, StudentProgress, WorkProgress, WorkState,
};
use crate::roster::PersonId;

/// Submission standings kept in memory, filled by [`InMemoryWorkProgress::stand`].
///
/// ```
/// use studio_ports::fakes::InMemoryWorkProgress;
/// use studio_ports::live_class::{LiveClassError, WorkProgress, WorkState};
/// use studio_ports::roster::PersonId;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// let progress = InMemoryWorkProgress::new();
/// let anyone = PersonId::from_uuid(Uuid::nil());
/// progress.faults().fail_next_call(LiveClassError::Unavailable("down".to_owned()));
/// assert!(progress.progress(&[anyone], &[]).await.is_err());
/// let found = progress.progress(&[anyone], &[]).await.unwrap_or_default();
/// assert_eq!(found[0].state, WorkState::Working);
/// # }
/// ```
pub struct InMemoryWorkProgress {
    standings: Mutex<BTreeMap<PersonId, (WorkState, u32, u32)>>,
    faults: Faults<LiveClassError>,
}

impl InMemoryWorkProgress {
    /// Every student working, nothing graded.
    #[must_use]
    pub fn new() -> Self {
        Self {
            standings: Mutex::new(BTreeMap::new()),
            faults: Faults::new(),
        }
    }

    /// Records that `student` stands at `state` with `graded` of `expected` labs graded.
    pub fn stand(&self, student: PersonId, state: WorkState, graded: u32, expected: u32) {
        lock(&self.standings).insert(student, (state, graded, expected));
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<LiveClassError> {
        &self.faults
    }
}

impl Default for InMemoryWorkProgress {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl WorkProgress for InMemoryWorkProgress {
    async fn progress(
        &self,
        students: &[PersonId],
        _assignments: &[Uuid],
    ) -> Result<Vec<StudentProgress>, LiveClassError> {
        self.faults.admit().await?;
        let standings = lock(&self.standings);
        Ok(students
            .iter()
            .map(|&student| {
                let (state, graded, expected) =
                    standings
                        .get(&student)
                        .copied()
                        .unwrap_or((WorkState::Working, 0, 0));
                StudentProgress {
                    student,
                    state,
                    graded,
                    expected,
                }
            })
            .collect())
    }
}

/// Model use kept in memory, filled by [`InMemoryModelUse::record`].
///
/// ```
/// use std::num::NonZeroU32;
/// use studio_ports::fakes::InMemoryModelUse;
/// use studio_ports::live_class::ModelUse;
/// use studio_ports::roster::PersonId;
/// use time::OffsetDateTime;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let diya = PersonId::from_uuid(Uuid::now_v7());
/// let model = InMemoryModelUse::new(NonZeroU32::MIN);
/// model.record(diya, 3, true);
/// let now = OffsetDateTime::now_utc();
///
/// let report = model.usage(&[diya], Uuid::now_v7(), now, now).await?;
/// assert_eq!(report.people[0].requests, 3);
/// # Ok(())
/// # }
/// ```
pub struct InMemoryModelUse {
    usual: NonZeroU32,
    people: Mutex<BTreeMap<PersonId, (u32, bool)>>,
    lengths: Mutex<BTreeMap<Uuid, NonZeroU32>>,
    waiting: Mutex<u32>,
    faults: Faults<LiveClassError>,
}

impl InMemoryModelUse {
    /// No use, nothing waiting, and `usual` as the usual answer length.
    #[must_use]
    pub fn new(usual: NonZeroU32) -> Self {
        Self {
            usual,
            people: Mutex::new(BTreeMap::new()),
            lengths: Mutex::new(BTreeMap::new()),
            waiting: Mutex::new(0),
            faults: Faults::new(),
        }
    }

    /// Records that `person` made `requests` requests, and whether they are here now.
    pub fn record(&self, person: PersonId, requests: u32, here: bool) {
        lock(&self.people).insert(person, (requests, here));
    }

    /// Sets how many requests are waiting for the model.
    pub fn wait(&self, waiting: u32) {
        *lock(&self.waiting) = waiting;
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<LiveClassError> {
        &self.faults
    }
}

#[async_trait]
impl ModelUse for InMemoryModelUse {
    async fn usage(
        &self,
        people: &[PersonId],
        session: Uuid,
        _since: OffsetDateTime,
        _now: OffsetDateTime,
    ) -> Result<ClassModelUse, LiveClassError> {
        self.faults.admit().await?;
        let known = lock(&self.people);
        Ok(ClassModelUse {
            people: people
                .iter()
                .map(|&person| {
                    let (requests, here) = known.get(&person).copied().unwrap_or((0, false));
                    PersonUse {
                        person,
                        requests,
                        here,
                    }
                })
                .collect(),
            waiting: *lock(&self.waiting),
            usual_answer_tokens: self.usual,
            class_answer_tokens: lock(&self.lengths).get(&session).copied(),
        })
    }

    async fn set_answer_length(
        &self,
        session: Uuid,
        tokens: NonZeroU32,
    ) -> Result<(), LiveClassError> {
        self.faults.admit().await?;
        lock(&self.lengths).insert(session, tokens);
        Ok(())
    }

    async fn restore_answer_length(&self, session: Uuid) -> Result<(), LiveClassError> {
        self.faults.admit().await?;
        lock(&self.lengths).remove(&session);
        Ok(())
    }
}
