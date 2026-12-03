use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_auth::service as accounts;
use studio_ports::roster::{BatchId, PersonId, Roster, RosterEntry, RosterError};

use crate::cohort::CohortId;
use crate::store;

pub struct ClassLists {
    pool: PgPool,
}

impl ClassLists {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn people_by_email(&self) -> Result<HashMap<String, PersonId>, RosterError> {
        Ok(accounts::users(&self.pool)
            .await
            .map_err(unavailable)?
            .into_iter()
            .filter_map(|user| {
                user.email
                    .map(|email| (email.to_lowercase(), PersonId::from_uuid(user.id.as_uuid())))
            })
            .collect())
    }
}

#[async_trait]
impl Roster for ClassLists {
    async fn batches_of(&self, student: PersonId) -> Result<Vec<BatchId>, RosterError> {
        let Some(email) = accounts::users(&self.pool)
            .await
            .map_err(unavailable)?
            .into_iter()
            .find(|user| user.id.as_uuid() == student.as_uuid())
            .and_then(|user| user.email)
        else {
            return Ok(Vec::new());
        };
        Ok(store::cohorts_enrolling(&self.pool, &email.to_lowercase())
            .await
            .map_err(unavailable)?
            .into_iter()
            .map(|cohort| BatchId::from_uuid(cohort.as_uuid()))
            .collect())
    }

    async fn students_of(&self, batch: BatchId) -> Result<Vec<RosterEntry>, RosterError> {
        let enrolments = store::enrolments(&self.pool, CohortId::from_uuid(batch.as_uuid()))
            .await
            .map_err(unavailable)?;
        let people = self.people_by_email().await?;
        Ok(enrolments
            .into_iter()
            .map(|enrolment| RosterEntry {
                person: people.get(&enrolment.email).copied(),
                roll_number: enrolment.roll_number,
                display_name: enrolment.display_name,
                email: enrolment.email,
            })
            .collect())
    }

    async fn batch_names(
        &self,
        batches: &[BatchId],
    ) -> Result<BTreeMap<BatchId, String>, RosterError> {
        Ok(store::cohorts(&self.pool)
            .await
            .map_err(unavailable)?
            .into_iter()
            .map(|cohort| (BatchId::from_uuid(cohort.id.as_uuid()), cohort.name))
            .filter(|(batch, _)| batches.contains(batch))
            .collect())
    }
}

fn unavailable(error: impl Display) -> RosterError {
    RosterError::Unavailable(error.to_string())
}
