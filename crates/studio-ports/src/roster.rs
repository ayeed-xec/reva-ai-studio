//! Which students are in which batch, for plugins that do not own the class lists.
//!
//! The people plugin keeps each batch's class list by email, so a student may be on a list
//! before they first sign in. Labs, grading and notifications ask through [`Roster`] instead of
//! reading the people plugin's tables.

use std::collections::BTreeMap;

use async_trait::async_trait;
use thiserror::Error;
use uuid::Uuid;

/// Answers who is enrolled where.
///
/// ```
/// use studio_ports::fakes::InMemoryRoster;
/// use studio_ports::roster::{BatchId, PersonId, Roster, RosterEntry};
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let batch = BatchId::from_uuid(Uuid::now_v7());
/// let diya = PersonId::from_uuid(Uuid::now_v7());
/// let roster = InMemoryRoster::new();
/// roster.name(batch, "Year 3 Batch 1");
/// roster.enrol(batch, RosterEntry {
///     roll_number: "R23CS0101".to_owned(),
///     display_name: "Diya Patel".to_owned(),
///     email: "diya.patel@example.edu".to_owned(),
///     person: Some(diya),
/// });
///
/// assert_eq!(roster.batches_of(diya).await?, [batch]);
/// assert_eq!(roster.students_of(batch).await?.len(), 1);
/// assert_eq!(roster.batch_names(&[batch]).await?[&batch], "Year 3 Batch 1");
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait Roster: Send + Sync {
    /// The batches whose class list holds this person's email, oldest batch first. Empty for
    /// a person on no list.
    async fn batches_of(&self, student: PersonId) -> Result<Vec<BatchId>, RosterError>;

    /// The class list of one batch, by roll number. Empty for a batch with no students or no
    /// batch with this id.
    async fn students_of(&self, batch: BatchId) -> Result<Vec<RosterEntry>, RosterError>;

    /// The names of these batches, as the people plugin shows them. A batch with no such id is
    /// left out.
    async fn batch_names(
        &self,
        batches: &[BatchId],
    ) -> Result<BTreeMap<BatchId, String>, RosterError>;
}

/// A batch of students, by its id in the people plugin.
///
/// ```
/// use studio_ports::roster::BatchId;
/// use uuid::Uuid;
///
/// assert_eq!(BatchId::from_uuid(Uuid::nil()).as_uuid(), Uuid::nil());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BatchId(Uuid);

impl BatchId {
    /// Wraps a batch id.
    #[must_use]
    pub const fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    /// The id as stored.
    #[must_use]
    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

/// A person who has signed in, by the id of their user record.
///
/// ```
/// use studio_ports::roster::PersonId;
/// use uuid::Uuid;
///
/// assert_eq!(PersonId::from_uuid(Uuid::nil()).as_uuid(), Uuid::nil());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PersonId(Uuid);

impl PersonId {
    /// Wraps a user id.
    #[must_use]
    pub const fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    /// The id as stored.
    #[must_use]
    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

/// One student on a class list.
///
/// ```
/// use studio_ports::roster::RosterEntry;
///
/// let entry = RosterEntry {
///     roll_number: "R23CS0101".to_owned(),
///     display_name: "Diya Patel".to_owned(),
///     email: "diya.patel@example.edu".to_owned(),
///     person: None,
/// };
/// assert!(entry.person.is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterEntry {
    /// The roll number, unique in the batch.
    pub roll_number: String,
    /// The name on the class list.
    pub display_name: String,
    /// The email on the class list, in lower case.
    pub email: String,
    /// The person with this email, once they have signed in.
    pub person: Option<PersonId>,
}

/// Why the class lists could not be read.
///
/// ```
/// use studio_ports::roster::RosterError;
///
/// let error = RosterError::Unavailable("the database is restarting".to_owned());
/// assert!(error.to_string().contains("try again"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum RosterError {
    /// The class lists could not be read; try again later.
    #[error("the class lists could not be read ({0}); try again in a minute")]
    Unavailable(String),
}
