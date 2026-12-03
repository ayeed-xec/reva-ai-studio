//! What a teacher sees of a class while it is in session, for plugins that do not own the figures.
//!
//! The labs plugin owns class sessions and composes the live view. Where each student stands in
//! their graded work comes from the grading plugin through [`WorkProgress`], and model use, the
//! queue and answer length come from the gateway through [`ModelUse`], instead of reading those
//! plugins' tables.

use std::num::NonZeroU32;

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::roster::PersonId;

/// Answers how far each student has got in the graded work of a class session.
///
/// ```
/// use studio_ports::fakes::InMemoryWorkProgress;
/// use studio_ports::live_class::{WorkProgress, WorkState};
/// use studio_ports::roster::PersonId;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let diya = PersonId::from_uuid(Uuid::now_v7());
/// let progress = InMemoryWorkProgress::new();
/// progress.stand(diya, WorkState::Done, 2, 2);
///
/// let found = progress.progress(&[diya], &[Uuid::now_v7()]).await?;
/// assert_eq!(found[0].state, WorkState::Done);
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait WorkProgress: Send + Sync {
    /// One entry for each of `students`, in the same order, describing their latest submissions
    /// to `assignments`. A student with no submission is [`WorkState::Working`]. Assignments
    /// that are not set up for grading are left out of the counts.
    async fn progress(
        &self,
        students: &[PersonId],
        assignments: &[Uuid],
    ) -> Result<Vec<StudentProgress>, LiveClassError>;
}

/// Where a student stands in the graded work of a class session.
///
/// ```
/// use studio_ports::live_class::WorkState;
///
/// assert_ne!(WorkState::Done, WorkState::Stuck);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkState {
    /// Every graded lab has a graded submission.
    Done,
    /// Still at it: no submission yet, or one waiting to be graded.
    Working,
    /// A submission could not be graded, or scored nothing.
    Stuck,
}

/// One student's standing, as counted from the latest submission to each lab.
///
/// ```
/// use studio_ports::live_class::{StudentProgress, WorkState};
/// use studio_ports::roster::PersonId;
/// use uuid::Uuid;
///
/// let progress = StudentProgress {
///     student: PersonId::from_uuid(Uuid::nil()),
///     state: WorkState::Working,
///     graded: 1,
///     expected: 3,
/// };
/// assert_eq!(progress.expected - progress.graded, 2);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StudentProgress {
    /// The student.
    pub student: PersonId,
    /// Where they stand.
    pub state: WorkState,
    /// How many labs have a graded submission.
    pub graded: u32,
    /// How many labs are set up for grading.
    pub expected: u32,
}

/// Answers how a class is using the model right now, and lets a teacher change the answer length
/// for the class session.
///
/// ```
/// use std::num::NonZeroU32;
/// use studio_ports::fakes::InMemoryModelUse;
/// use studio_ports::live_class::ModelUse;
/// use time::OffsetDateTime;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let session = Uuid::now_v7();
/// let model = InMemoryModelUse::new(NonZeroU32::MIN);
/// let now = OffsetDateTime::now_utc();
/// model.set_answer_length(session, NonZeroU32::MIN).await?;
///
/// let report = model.usage(&[], session, now, now).await?;
/// assert_eq!(report.class_answer_tokens, Some(NonZeroU32::MIN));
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait ModelUse: Send + Sync {
    /// Model use by `people` from `since` until `now`, the requests waiting for the model, and
    /// the answer length that applies to the class session `session`.
    async fn usage(
        &self,
        people: &[PersonId],
        session: Uuid,
        since: OffsetDateTime,
        now: OffsetDateTime,
    ) -> Result<ClassModelUse, LiveClassError>;

    /// Sets how long the model's answers may be for `session`, for as long as it runs.
    async fn set_answer_length(
        &self,
        session: Uuid,
        tokens: NonZeroU32,
    ) -> Result<(), LiveClassError>;

    /// Returns `session` to the usual answer length. Nothing happens when it was never changed.
    async fn restore_answer_length(&self, session: Uuid) -> Result<(), LiveClassError>;
}

/// How a class is using the model.
///
/// ```
/// use std::num::NonZeroU32;
/// use studio_ports::live_class::ClassModelUse;
///
/// let report = ClassModelUse {
///     people: Vec::new(),
///     waiting: 0,
///     usual_answer_tokens: NonZeroU32::MIN,
///     class_answer_tokens: None,
/// };
/// assert!(report.class_answer_tokens.is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassModelUse {
    /// One entry for each person asked about, in the same order.
    pub people: Vec<PersonUse>,
    /// Live class requests waiting for the model right now, across every class.
    pub waiting: u32,
    /// The answer length labs get unless a class session changes it.
    pub usual_answer_tokens: NonZeroU32,
    /// The answer length set for this class session, if a teacher changed it.
    pub class_answer_tokens: Option<NonZeroU32>,
}

/// One person's model use.
///
/// ```
/// use studio_ports::live_class::PersonUse;
/// use studio_ports::roster::PersonId;
/// use uuid::Uuid;
///
/// let person = PersonUse { person: PersonId::from_uuid(Uuid::nil()), requests: 4, here: true };
/// assert!(person.here);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PersonUse {
    /// The person.
    pub person: PersonId,
    /// How many requests they made to the model since the class session began.
    pub requests: u32,
    /// Whether they have a notebook open or asked the model in the last few minutes.
    pub here: bool,
}

/// Why the class figures could not be read or changed.
///
/// ```
/// use studio_ports::live_class::LiveClassError;
///
/// let error = LiveClassError::Unavailable("the database is restarting".to_owned());
/// assert!(error.to_string().contains("try again"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum LiveClassError {
    /// The figures could not be read; try again later.
    #[error("the class figures could not be read ({0}); try again in a minute")]
    Unavailable(String),
    /// The change was not accepted; the message says what to change.
    #[error("{0}")]
    Refused(String),
}
