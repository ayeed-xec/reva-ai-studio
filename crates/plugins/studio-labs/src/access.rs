use std::sync::Arc;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_plugin::{Caller, Permission, Reach, Scope};
use studio_ports::labs::{LabAccess, LabAccessError, LabStanding};
use studio_ports::roster::{BatchId, PersonId, Roster};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{CohortId, LabId};
use crate::error::LabError;
use crate::live;
use crate::store;
use crate::{AUTHOR, MANAGE_TEAM, PUBLISH};

const SEEING: [Permission; 3] = [AUTHOR, PUBLISH, MANAGE_TEAM];

#[derive(Clone, Copy)]
pub(crate) enum Need {
    See,
    Edit,
    Publish,
    ManageTeam,
}

pub(crate) fn reach(caller: &Caller, lab: LabId, need: Need) -> Result<(), LabError> {
    let scope = Scope::Lab(lab.as_uuid());
    if !SEEING
        .iter()
        .any(|&permission| caller.holds_on(permission, scope))
    {
        return Err(LabError::LabNotFound);
    }
    let (permission, refusal) = match need {
        Need::See => return Ok(()),
        Need::Edit => (AUTHOR, LabError::NotLead),
        Need::Publish => (PUBLISH, LabError::NotLabTeacher),
        Need::ManageTeam => (MANAGE_TEAM, LabError::TeamLocked),
    };
    if caller.holds_on(permission, scope) {
        Ok(())
    } else {
        Err(refusal)
    }
}

pub(crate) fn teaches_batch(caller: &Caller, cohort: CohortId) -> Result<(), LabError> {
    if caller.holds_on(PUBLISH, Scope::Batch(cohort.as_uuid())) {
        Ok(())
    } else {
        Err(LabError::NotBatchTeacher)
    }
}

pub(crate) fn visible_labs(caller: &Caller) -> Option<Vec<Uuid>> {
    let mut labs = Vec::new();
    for permission in SEEING {
        match caller.reach(permission) {
            Some(Reach::Everywhere) => return None,
            Some(Reach::Within(scopes)) => {
                labs.extend(scopes.iter().filter_map(|scope| match scope {
                    Scope::Lab(lab) => Some(*lab),
                    Scope::Batch(_) => None,
                }));
            }
            None => {}
        }
    }
    Some(labs)
}

pub struct LabStandings {
    pool: PgPool,
    roster: Arc<dyn Roster>,
}

impl LabStandings {
    pub fn new(pool: PgPool, roster: Arc<dyn Roster>) -> Self {
        Self { pool, roster }
    }
}

#[async_trait]
impl LabAccess for LabStandings {
    async fn standing(
        &self,
        code: &str,
        person: PersonId,
        now: OffsetDateTime,
    ) -> Result<LabStanding, LabAccessError> {
        let batches: Vec<Uuid> = self
            .roster
            .batches_of(person)
            .await
            .map_err(|error| LabAccessError::Unavailable(error.to_string()))?
            .into_iter()
            .map(BatchId::as_uuid)
            .collect();
        let labs = store::labs_coded(&self.pool, code, &batches, now)
            .await
            .map_err(|error| LabAccessError::Unavailable(error.to_string()))?;
        let class_session = live::store::running_session(&self.pool, &batches, now)
            .await
            .map_err(|error| LabAccessError::Unavailable(error.to_string()))?;
        Ok(LabStanding {
            class_session,
            open_to_person: labs.iter().any(|&(_, open)| open),
            labs: labs.into_iter().map(|(lab, _)| lab).collect(),
        })
    }
}
