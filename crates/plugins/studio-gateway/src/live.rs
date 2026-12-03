mod store;

use std::collections::HashMap;
use std::fmt::Display;
use std::num::NonZeroU32;
use std::sync::Arc;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_ports::live_class::{ClassModelUse, LiveClassError, ModelUse, PersonUse};
use studio_ports::roster::PersonId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::Caps;
use crate::error::GatewayError;
use crate::gateway::Gateway;

const HERE_WITHIN: time::Duration = time::Duration::minutes(10);

pub struct ClassModelUsage {
    pool: PgPool,
    gateway: Arc<Gateway>,
}

impl ClassModelUsage {
    pub(crate) fn new(pool: PgPool, gateway: Arc<Gateway>) -> Self {
        Self { pool, gateway }
    }
}

fn unavailable(error: impl Display) -> LiveClassError {
    LiveClassError::Unavailable(error.to_string())
}

#[async_trait]
impl ModelUse for ClassModelUsage {
    async fn usage(
        &self,
        people: &[PersonId],
        session: Uuid,
        since: OffsetDateTime,
        now: OffsetDateTime,
    ) -> Result<ClassModelUse, LiveClassError> {
        let settings = self
            .gateway
            .settings(&self.pool)
            .await
            .map_err(unavailable)?;
        let ids: Vec<Uuid> = people.iter().map(|person| person.as_uuid()).collect();
        let rows = store::people_use(
            &self.pool,
            &ids,
            since,
            now,
            now.saturating_sub(HERE_WITHIN),
        )
        .await
        .map_err(unavailable)?;
        let found: HashMap<Uuid, (i64, bool)> = rows
            .into_iter()
            .map(|row| (row.user, (row.requests, row.here)))
            .collect();
        let waiting = self.gateway.scheduler.snapshot().classes.live_class.waiting;
        Ok(ClassModelUse {
            people: people
                .iter()
                .map(|&person| {
                    let (requests, here) =
                        found.get(&person.as_uuid()).copied().unwrap_or((0, false));
                    PersonUse {
                        person,
                        requests: u32::try_from(requests).unwrap_or(u32::MAX),
                        here,
                    }
                })
                .collect(),
            waiting: u32::try_from(waiting).unwrap_or(u32::MAX),
            usual_answer_tokens: settings.lab_caps.completion_tokens,
            class_answer_tokens: store::class_answer_length(&self.pool, session)
                .await
                .map_err(unavailable)?,
        })
    }

    async fn set_answer_length(
        &self,
        session: Uuid,
        tokens: NonZeroU32,
    ) -> Result<(), LiveClassError> {
        Caps {
            prompt_tokens: NonZeroU32::MIN,
            completion_tokens: tokens,
        }
        .check("Answer length")
        .map_err(|invalid| LiveClassError::Refused(invalid.0))?;
        store::save_class_answer_length(&self.pool, session, tokens)
            .await
            .map_err(unavailable)
    }

    async fn restore_answer_length(&self, session: Uuid) -> Result<(), LiveClassError> {
        store::delete_class_answer_length(&self.pool, session)
            .await
            .map_err(unavailable)
    }
}

pub(crate) async fn class_answer_tokens(
    pool: &PgPool,
    session: Option<Uuid>,
) -> Result<Option<NonZeroU32>, GatewayError> {
    match session {
        Some(session) => store::class_answer_length(pool, session).await,
        None => Ok(None),
    }
}
