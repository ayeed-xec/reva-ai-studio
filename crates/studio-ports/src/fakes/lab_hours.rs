use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use time::OffsetDateTime;

use crate::fakes::Faults;
use crate::lab_hours::{LabHours, LabHoursError, RestrictedLab};
use crate::roster::PersonId;

/// Labs that limit AI help, held in memory for each person.
///
/// ```
/// use studio_ports::fakes::InMemoryLabHours;
/// use studio_ports::lab_hours::{LabHours, LabHoursError};
/// use studio_ports::roster::PersonId;
/// use time::OffsetDateTime;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// let hours = InMemoryLabHours::new();
/// hours.faults().fail_next_call(LabHoursError::Unavailable("down".to_owned()));
/// let person = PersonId::from_uuid(Uuid::now_v7());
/// assert!(hours.restricted_lab(person, OffsetDateTime::now_utc()).await.is_err());
/// # }
/// ```
pub struct InMemoryLabHours {
    labs: Mutex<HashMap<PersonId, Vec<RestrictedLab>>>,
    faults: Faults<LabHoursError>,
}

impl InMemoryLabHours {
    /// No person is in any lab.
    #[must_use]
    pub fn new() -> Self {
        Self {
            labs: Mutex::new(HashMap::new()),
            faults: Faults::new(),
        }
    }

    /// Puts `person` in `lab` for its time window.
    pub fn hold(&self, person: PersonId, lab: RestrictedLab) {
        self.labs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(person)
            .or_default()
            .push(lab);
    }

    /// Takes every lab away from `person`.
    pub fn clear(&self, person: PersonId) {
        self.labs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&person);
    }

    /// The latency and failures applied to calls.
    #[must_use]
    pub fn faults(&self) -> &Faults<LabHoursError> {
        &self.faults
    }
}

impl Default for InMemoryLabHours {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl LabHours for InMemoryLabHours {
    async fn restricted_lab(
        &self,
        person: PersonId,
        at: OffsetDateTime,
    ) -> Result<Option<RestrictedLab>, LabHoursError> {
        self.faults.admit().await?;
        let labs = self.labs.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(labs
            .get(&person)
            .into_iter()
            .flatten()
            .filter(|lab| lab.running_at(at))
            .max_by_key(|lab| lab.ends_at)
            .cloned())
    }
}
