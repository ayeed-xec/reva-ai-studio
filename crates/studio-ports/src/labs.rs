//! Who may use a lab, for plugins that do not own the labs.
//!
//! The gateway mints per-lab access tokens and answers model calls made with them. It asks through
//! [`LabAccess`] whether the lab exists and is open to the person, instead of reading the labs
//! plugin's tables.

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::roster::PersonId;

/// Answers where a lab code leads and whether a student may work on it now.
///
/// ```
/// use studio_ports::fakes::InMemoryLabAccess;
/// use studio_ports::labs::LabAccess;
/// use studio_ports::roster::PersonId;
/// use time::OffsetDateTime;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let lab = Uuid::now_v7();
/// let diya = PersonId::from_uuid(Uuid::now_v7());
/// let labs = InMemoryLabAccess::new();
/// labs.open_to("g21", lab, diya);
///
/// let standing = labs.standing("g21", diya, OffsetDateTime::now_utc()).await?;
/// assert_eq!(standing.labs, [lab]);
/// assert!(standing.open_to_person);
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait LabAccess: Send + Sync {
    /// The labs whose code is `code`, ignoring case, whether one of them is open now to a
    /// batch whose class list holds `person`, and the class session that batch is in now.
    /// Empty for an unknown code.
    async fn standing(
        &self,
        code: &str,
        person: PersonId,
        now: OffsetDateTime,
    ) -> Result<LabStanding, LabAccessError>;
}

/// What [`LabAccess::standing`] found for one lab code.
///
/// ```
/// use studio_ports::labs::LabStanding;
///
/// let unknown = LabStanding::default();
/// assert!(unknown.labs.is_empty() && !unknown.open_to_person);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LabStanding {
    /// The ids of the labs with this code, so a caller can check rights held on a lab.
    pub labs: Vec<Uuid>,
    /// Whether one of them is published, and already open, to a batch the person is in.
    pub open_to_person: bool,
    /// The class session of a batch the person is in that is running now, when there is one.
    pub class_session: Option<Uuid>,
}

/// Why the labs could not be read.
///
/// ```
/// use studio_ports::labs::LabAccessError;
///
/// let error = LabAccessError::Unavailable("the database is restarting".to_owned());
/// assert!(error.to_string().contains("try again"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum LabAccessError {
    /// The labs could not be read; try again later.
    #[error("the labs could not be read ({0}); try again in a minute")]
    Unavailable(String),
}
