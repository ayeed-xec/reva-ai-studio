//! How far each student has got with a published lab, for plugins that do not own grading.
//!
//! The grading plugin keeps submissions, released grades and extensions. Labs shows each
//! student where they stand and each batch how many have submitted; notifications reminds only
//! the students who still have work to hand in. Both ask through [`Submissions`] instead of
//! reading the grading plugin's tables.

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::roster::PersonId;

/// Answers who has submitted to a published lab, whose work is graded, and who has more time.
///
/// ```
/// use studio_ports::fakes::InMemorySubmissions;
/// use studio_ports::roster::PersonId;
/// use studio_ports::submissions::{Stage, StudentProgress, Submissions};
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let lab = Uuid::now_v7();
/// let diya = PersonId::from_uuid(Uuid::now_v7());
/// let submissions = InMemorySubmissions::new();
/// submissions.record(StudentProgress { assignment: lab, person: diya, stage: Stage::Submitted, extended_to: None });
///
/// let progress = submissions.progress(&[lab]).await?;
/// assert_eq!(progress.len(), 1);
/// assert_eq!(progress[0].stage, Stage::Submitted);
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait Submissions: Send + Sync {
    /// Every student who has submitted to, or been given more time on, one of these published
    /// labs. A student who is not listed has not started.
    async fn progress(
        &self,
        assignments: &[Uuid],
    ) -> Result<Vec<StudentProgress>, SubmissionsError>;
}

/// Where one student stands on one published lab.
///
/// ```
/// use studio_ports::roster::PersonId;
/// use studio_ports::submissions::{Stage, StudentProgress};
/// use uuid::Uuid;
///
/// let progress = StudentProgress {
///     assignment: Uuid::nil(),
///     person: PersonId::from_uuid(Uuid::nil()),
///     stage: Stage::NotStarted,
///     extended_to: None,
/// };
/// assert!(!progress.stage.has_submitted());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudentProgress {
    /// The published lab, by its assignment id in the labs plugin.
    pub assignment: Uuid,
    /// The student.
    pub person: PersonId,
    /// How far they have got.
    pub stage: Stage,
    /// Their own due time, when a teacher gave them more time.
    pub extended_to: Option<OffsetDateTime>,
}

/// How far a student has got with a published lab.
///
/// ```
/// use studio_ports::submissions::Stage;
///
/// assert!(Stage::Graded.has_submitted());
/// assert!(!Stage::NotStarted.has_submitted());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// Nothing handed in yet.
    NotStarted,
    /// Handed in; the grade is not yet released to the student.
    Submitted,
    /// Handed in, graded, and the grade is released to the student.
    Graded,
}

impl Stage {
    /// Whether the student has handed in work.
    #[must_use]
    pub fn has_submitted(self) -> bool {
        self != Self::NotStarted
    }
}

/// Why the submissions could not be read.
///
/// ```
/// use studio_ports::submissions::SubmissionsError;
///
/// let error = SubmissionsError::Unavailable("the database is restarting".to_owned());
/// assert!(error.to_string().contains("try again"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum SubmissionsError {
    /// The submissions could not be read; try again later.
    #[error("the submissions could not be read ({0}); try again in a minute")]
    Unavailable(String),
}
