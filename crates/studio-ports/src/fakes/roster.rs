use std::collections::BTreeMap;
use std::sync::Mutex;

use async_trait::async_trait;

use super::{Faults, lock};
use crate::roster::{BatchId, PersonId, Roster, RosterEntry, RosterError};

/// Class lists kept in memory, filled by [`InMemoryRoster::enrol`] and [`InMemoryRoster::name`].
///
/// ```
/// use studio_ports::fakes::InMemoryRoster;
/// use studio_ports::roster::{BatchId, Roster, RosterError};
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// let roster = InMemoryRoster::new();
/// roster.faults().fail_next_call(RosterError::Unavailable("down".to_owned()));
/// assert!(roster.students_of(BatchId::from_uuid(Uuid::nil())).await.is_err());
/// assert_eq!(roster.students_of(BatchId::from_uuid(Uuid::nil())).await, Ok(Vec::new()));
/// # }
/// ```
pub struct InMemoryRoster {
    batches: Mutex<BTreeMap<BatchId, Vec<RosterEntry>>>,
    names: Mutex<BTreeMap<BatchId, String>>,
    faults: Faults<RosterError>,
}

impl InMemoryRoster {
    /// Class lists with no batches.
    #[must_use]
    pub fn new() -> Self {
        Self {
            batches: Mutex::new(BTreeMap::new()),
            names: Mutex::new(BTreeMap::new()),
            faults: Faults::new(),
        }
    }

    /// Adds `entry` to the class list of `batch`, keeping the list in roll number order.
    pub fn enrol(&self, batch: BatchId, entry: RosterEntry) {
        let mut batches = lock(&self.batches);
        let list = batches.entry(batch).or_default();
        list.push(entry);
        list.sort_by(|left, right| left.roll_number.cmp(&right.roll_number));
    }

    /// Names `batch`.
    pub fn name(&self, batch: BatchId, name: &str) {
        lock(&self.names).insert(batch, name.to_owned());
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<RosterError> {
        &self.faults
    }
}

impl Default for InMemoryRoster {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Roster for InMemoryRoster {
    async fn batches_of(&self, student: PersonId) -> Result<Vec<BatchId>, RosterError> {
        self.faults.admit().await?;
        Ok(lock(&self.batches)
            .iter()
            .filter(|(_, list)| list.iter().any(|entry| entry.person == Some(student)))
            .map(|(batch, _)| *batch)
            .collect())
    }

    async fn students_of(&self, batch: BatchId) -> Result<Vec<RosterEntry>, RosterError> {
        self.faults.admit().await?;
        Ok(lock(&self.batches).get(&batch).cloned().unwrap_or_default())
    }

    async fn batch_names(
        &self,
        batches: &[BatchId],
    ) -> Result<BTreeMap<BatchId, String>, RosterError> {
        self.faults.admit().await?;
        Ok(lock(&self.names)
            .iter()
            .filter(|(batch, _)| batches.contains(batch))
            .map(|(batch, name)| (*batch, name.clone()))
            .collect())
    }
}
