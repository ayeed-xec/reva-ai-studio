//! Whether a student is inside a lab that limits AI help, for plugins that do not own labs or the timetable.
//!
//! The gateway pauses a person's personal access keys while a confirmed lab of a batch they are
//! enrolled in as a student is running and that lab has an experiment whose AI help is hints only
//! or off. The timetable, the
//! batches and the experiments belong to other plugins, so the host answers through
//! [`LabHours`] instead of the gateway reading their tables.

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::experiments::AiHelpLevel;
use crate::roster::PersonId;

/// Answers whether a person is inside a lab that limits AI help.
///
/// ```
/// use studio_ports::fakes::InMemoryLabHours;
/// use studio_ports::experiments::AiHelpLevel;
/// use studio_ports::lab_hours::{LabHours, RestrictedLab};
/// use studio_ports::roster::PersonId;
/// use time::OffsetDateTime;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let asha = PersonId::from_uuid(Uuid::now_v7());
/// let now = OffsetDateTime::now_utc();
/// let hours = InMemoryLabHours::new();
/// hours.hold(asha, RestrictedLab {
///     reservation: Uuid::now_v7(),
///     title: "Linear regression".to_owned(),
///     starts_at: now - time::Duration::minutes(30),
///     ends_at: now + time::Duration::minutes(90),
///     help: AiHelpLevel::Hints,
/// });
/// assert!(hours.restricted_lab(asha, now).await?.is_some());
/// assert!(hours.restricted_lab(asha, now + time::Duration::hours(2)).await?.is_none());
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait LabHours: Send + Sync {
    /// The confirmed lab of a batch the person is enrolled in as a student, and does not teach,
    /// that is running at `at` and has an experiment whose AI help is hints only or off, or `None`.
    /// The person's global roles do not matter. When several match, the one that ends last.
    async fn restricted_lab(
        &self,
        person: PersonId,
        at: OffsetDateTime,
    ) -> Result<Option<RestrictedLab>, LabHoursError>;
}

/// A running lab whose experiments limit AI help.
///
/// ```
/// use studio_ports::experiments::AiHelpLevel;
/// use studio_ports::lab_hours::RestrictedLab;
/// use time::OffsetDateTime;
/// use uuid::Uuid;
///
/// let lab = RestrictedLab {
///     reservation: Uuid::nil(),
///     title: "Neural networks".to_owned(),
///     starts_at: OffsetDateTime::UNIX_EPOCH,
///     ends_at: OffsetDateTime::UNIX_EPOCH + time::Duration::hours(2),
///     help: AiHelpLevel::Off,
/// };
/// assert!(lab.running_at(OffsetDateTime::UNIX_EPOCH + time::Duration::hours(1)));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestrictedLab {
    /// The timetable entry of the lab.
    pub reservation: Uuid,
    /// The lab's title as the timetable shows it.
    pub title: String,
    /// When the lab starts.
    pub starts_at: OffsetDateTime,
    /// When the lab ends.
    pub ends_at: OffsetDateTime,
    /// The strictest AI help among the lab's experiments: hints only or off.
    pub help: AiHelpLevel,
}

impl RestrictedLab {
    /// Whether `at` falls inside the lab's time window.
    #[must_use]
    pub fn running_at(&self, at: OffsetDateTime) -> bool {
        self.starts_at <= at && at < self.ends_at
    }
}

/// No lab ever limits AI help: for hosts and tests without a timetable.
///
/// ```
/// use studio_ports::lab_hours::{LabHours, NoLabHours};
/// use studio_ports::roster::PersonId;
/// use time::OffsetDateTime;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let person = PersonId::from_uuid(Uuid::now_v7());
/// assert!(NoLabHours.restricted_lab(person, OffsetDateTime::now_utc()).await?.is_none());
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLabHours;

#[async_trait]
impl LabHours for NoLabHours {
    async fn restricted_lab(
        &self,
        _person: PersonId,
        _at: OffsetDateTime,
    ) -> Result<Option<RestrictedLab>, LabHoursError> {
        Ok(None)
    }
}

/// Why the labs could not be checked.
///
/// ```
/// use studio_ports::lab_hours::LabHoursError;
///
/// let error = LabHoursError::Unavailable("database restarting".to_owned());
/// assert!(error.to_string().contains("database restarting"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum LabHoursError {
    /// The timetable or the labs could not be read.
    #[error("the running labs could not be read ({0}); try again in a minute")]
    Unavailable(String),
}
