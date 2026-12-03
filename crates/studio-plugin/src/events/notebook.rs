use uuid::Uuid;

use crate::{Event, UserId};

/// A person's notebook for a lab stopped: they stopped it, it was stopped for being idle, or
/// they left it.
///
/// The gateway revokes that person's lab access tokens for the lab, so a token copied out of a
/// notebook ends with the notebook instead of at its expiry.
///
/// ```
/// use studio_plugin::UserId;
/// use studio_plugin::events::NotebookStopped;
/// use uuid::Uuid;
///
/// let stopped = NotebookStopped {
///     user: UserId::from_uuid(Uuid::nil()),
///     lab: "y1-numpy".to_owned(),
/// };
///
/// assert_eq!(stopped.lab, "y1-numpy");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotebookStopped {
    /// Whose notebook stopped.
    pub user: UserId,
    /// The lab id the notebook's model calls carry, such as `y1-numpy`.
    pub lab: String,
}

impl Event for NotebookStopped {
    const NAME: &'static str = "notebooks.stopped";
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotebookSubmitted {
    pub student: UserId,
    pub lab: Uuid,
    pub notebook_key: String,
}

impl Event for NotebookSubmitted {
    const NAME: &'static str = "grading.notebook_submitted";
}
