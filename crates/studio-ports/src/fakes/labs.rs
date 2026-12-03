use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use async_trait::async_trait;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Faults, lock};
use crate::labs::{LabAccess, LabAccessError, LabStanding};
use crate::roster::PersonId;

/// Labs kept in memory, filled by [`InMemoryLabAccess::open_to`] and
/// [`InMemoryLabAccess::open_to_everyone`].
///
/// ```
/// use studio_ports::fakes::InMemoryLabAccess;
/// use studio_ports::labs::{LabAccess, LabAccessError};
/// use studio_ports::roster::PersonId;
/// use time::OffsetDateTime;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// let labs = InMemoryLabAccess::new();
/// let anyone = PersonId::from_uuid(Uuid::nil());
/// labs.faults().fail_next_call(LabAccessError::Unavailable("down".to_owned()));
/// assert!(labs.standing("g21", anyone, OffsetDateTime::UNIX_EPOCH).await.is_err());
/// assert_eq!(
///     labs.standing("g21", anyone, OffsetDateTime::UNIX_EPOCH).await.map(|found| found.labs),
///     Ok(Vec::new())
/// );
/// # }
/// ```
pub struct InMemoryLabAccess {
    labs: Mutex<BTreeMap<String, Opening>>,
    session: Mutex<Option<Uuid>>,
    faults: Faults<LabAccessError>,
}

#[derive(Clone)]
struct Opening {
    lab: Uuid,
    everyone: bool,
    people: BTreeSet<PersonId>,
}

impl InMemoryLabAccess {
    /// No labs.
    #[must_use]
    pub fn new() -> Self {
        Self {
            labs: Mutex::new(BTreeMap::new()),
            session: Mutex::new(None),
            faults: Faults::new(),
        }
    }

    /// Opens the lab `lab`, known by `code`, to `person`.
    pub fn open_to(&self, code: &str, lab: Uuid, person: PersonId) {
        self.open(code, lab, |opening| {
            opening.people.insert(person);
        });
    }

    /// Opens the lab `lab`, known by `code`, to every person.
    pub fn open_to_everyone(&self, code: &str, lab: Uuid) {
        self.open(code, lab, |opening| opening.everyone = true);
    }

    /// Reports `session` as the class session running now for every person asked about.
    pub fn run_session(&self, session: Uuid) {
        *lock(&self.session) = Some(session);
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<LabAccessError> {
        &self.faults
    }

    fn open(&self, code: &str, lab: Uuid, change: impl FnOnce(&mut Opening)) {
        let mut labs = lock(&self.labs);
        change(labs.entry(code.to_lowercase()).or_insert_with(|| Opening {
            lab,
            everyone: false,
            people: BTreeSet::new(),
        }));
    }
}

impl Default for InMemoryLabAccess {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl LabAccess for InMemoryLabAccess {
    async fn standing(
        &self,
        code: &str,
        person: PersonId,
        _now: OffsetDateTime,
    ) -> Result<LabStanding, LabAccessError> {
        self.faults.admit().await?;
        let class_session = *lock(&self.session);
        Ok(lock(&self.labs)
            .get(&code.to_lowercase())
            .map(|opening| LabStanding {
                labs: vec![opening.lab],
                open_to_person: opening.everyone || opening.people.contains(&person),
                class_session,
            })
            .unwrap_or_default())
    }
}
