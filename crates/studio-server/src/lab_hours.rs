mod store;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_ports::experiments::AiHelpLevel;
use studio_ports::lab_hours::{LabHours, LabHoursError, RestrictedLab};
use studio_ports::roster::PersonId;
use time::OffsetDateTime;

pub struct TimetableLabHours {
    pool: PgPool,
}

impl TimetableLabHours {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl LabHours for TimetableLabHours {
    async fn restricted_lab(
        &self,
        person: PersonId,
        at: OffsetDateTime,
    ) -> Result<Option<RestrictedLab>, LabHoursError> {
        let found = store::restricted_lab(&self.pool, person.as_uuid(), at)
            .await
            .map_err(|error| LabHoursError::Unavailable(error.to_string()))?;
        Ok(found.map(|row| RestrictedLab {
            reservation: row.id,
            title: row.title,
            starts_at: row.starts_at,
            ends_at: row.ends_at,
            help: if row.help_off {
                AiHelpLevel::Off
            } else {
                AiHelpLevel::Hints
            },
        }))
    }
}
