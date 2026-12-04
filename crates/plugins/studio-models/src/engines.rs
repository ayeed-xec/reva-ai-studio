use std::sync::Arc;

use sqlx::PgPool;
use studio_auth::secret::SecretString;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::PRIVATE_PREFIX;
use crate::engine::{self, key_name};
use crate::service::{Desk, within};
use crate::store;

pub struct Engines {
    pool: PgPool,
    desk: Arc<Desk>,
}

pub struct PrivateEngine {
    pub base_url: String,
    pub api_key: SecretString,
}

#[derive(Debug, thiserror::Error)]
#[error("the private models could not be read: {0}")]
pub struct EnginesError(String);

fn failed(error: impl std::fmt::Display) -> EnginesError {
    EnginesError(error.to_string())
}

impl Engines {
    pub(crate) fn new(pool: PgPool, desk: Arc<Desk>) -> Self {
        Self { pool, desk }
    }

    pub fn is_private(served_name: &str) -> bool {
        served_name.starts_with(PRIVATE_PREFIX)
    }

    pub async fn running(
        &self,
        owner: Uuid,
        now: OffsetDateTime,
    ) -> Result<Vec<String>, EnginesError> {
        Ok(engine::observed_of(&self.pool, &self.desk, owner, now)
            .await
            .map_err(failed)?
            .into_iter()
            .filter(|engine| engine.address.is_some() && engine.state.live())
            .map(|engine| engine.served_name)
            .collect())
    }

    pub async fn engine(
        &self,
        owner: Uuid,
        served_name: &str,
        now: OffsetDateTime,
    ) -> Result<Option<PrivateEngine>, EnginesError> {
        if !Self::is_private(served_name) {
            return Ok(None);
        }
        let Some(row) = store::running_engine(&self.pool, owner, served_name, now)
            .await
            .map_err(failed)?
        else {
            let observed = engine::observed_of(&self.pool, &self.desk, owner, now)
                .await
                .map_err(failed)?;
            return match observed
                .into_iter()
                .find(|engine| engine.served_name == served_name && engine.address.is_some())
            {
                Some(row) => self.dial(&row).await,
                None => Ok(None),
            };
        };
        self.dial(&row).await
    }

    async fn dial(&self, row: &store::EngineRow) -> Result<Option<PrivateEngine>, EnginesError> {
        let Some(address) = &row.address else {
            return Ok(None);
        };
        let Some(api_key) = within(self.desk.secrets.read(&key_name(row.id)))
            .await
            .map_err(failed)?
        else {
            return Ok(None);
        };
        let host = if address.contains(':') {
            format!("[{address}]")
        } else {
            address.clone()
        };
        Ok(Some(PrivateEngine {
            base_url: format!("http://{host}:{}/v1", self.desk.settings.engine_port),
            api_key,
        }))
    }

    pub async fn withheld(&self, served_name: &str) -> Result<bool, EnginesError> {
        store::withheld(&self.pool, served_name)
            .await
            .map_err(failed)
    }
}
