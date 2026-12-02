//! Events of teaching: labs published to batches and grades released.

use time::OffsetDateTime;
use uuid::Uuid;

use crate::{Event, UserId};

/// A lab version was published to one batch, with that batch's dates.
///
/// Published by the labs plugin once the publication is saved. Grading sets up the lab's
/// grading from it and notifications tell the batch's students.
///
/// ```
/// use studio_plugin::UserId;
/// use studio_plugin::events::teaching::LabPublished;
/// use time::{Duration, OffsetDateTime};
/// use uuid::Uuid;
///
/// let published = LabPublished {
///     assignment: Uuid::now_v7(),
///     lab: Uuid::now_v7(),
///     batch: Uuid::now_v7(),
///     version: 2,
///     title: "Intro to NumPy".to_owned(),
///     checks_key: "labs/intro-to-numpy/v2/checks.py".to_owned(),
///     opens_at: OffsetDateTime::UNIX_EPOCH,
///     due_at: OffsetDateTime::UNIX_EPOCH + Duration::weeks(1),
///     published_by: UserId::from_uuid(Uuid::nil()),
/// };
///
/// assert!(published.due_at > published.opens_at);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabPublished {
    /// The publication: this lab version for this batch.
    pub assignment: Uuid,
    /// The lab.
    pub lab: Uuid,
    /// The batch it was published to.
    pub batch: Uuid,
    /// The published version number.
    pub version: u32,
    /// The lab's title, as students see it.
    pub title: String,
    /// The blob key of the version's `checks.py`.
    pub checks_key: String,
    /// When students of the batch can start.
    pub opens_at: OffsetDateTime,
    /// When work is due.
    pub due_at: OffsetDateTime,
    /// Who published it.
    pub published_by: UserId,
}

impl Event for LabPublished {
    const NAME: &'static str = "labs.published";
}

/// Grades of one publication were released to its batch's students.
///
/// Published by the grading plugin; notifications tell each student.
///
/// ```
/// use studio_plugin::{Event, UserId};
/// use studio_plugin::events::teaching::GradesReleased;
/// use uuid::Uuid;
///
/// let released = GradesReleased {
///     assignment: Uuid::now_v7(),
///     batch: Uuid::now_v7(),
///     released_by: UserId::from_uuid(Uuid::nil()),
/// };
///
/// assert_eq!(GradesReleased::NAME, "grading.released");
/// assert_ne!(released.assignment, released.batch);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GradesReleased {
    /// The publication whose grades were released.
    pub assignment: Uuid,
    /// The batch it was published to.
    pub batch: Uuid,
    /// Who released them.
    pub released_by: UserId,
}

impl Event for GradesReleased {
    const NAME: &'static str = "grading.released";
}
