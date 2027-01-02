use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_db::DbError;
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::{Job, JobHandler, PluginState, UserId};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::error::NotebookError;
use crate::hub::hub_name;
use crate::{Shared, runtime};

#[derive(Serialize, Deserialize)]
pub(crate) struct ReapGpu {}

impl Job for ReapGpu {
    const KIND: &'static str = "notebooks.reap_gpu";
}

pub(crate) fn handler(shared: Arc<Shared>) -> JobHandler {
    JobHandler::new(move |_: ReapGpu, state: PluginState| {
        let shared = Arc::clone(&shared);
        async move { reap(&shared, &state).await }
    })
}

async fn reap(shared: &Shared, state: &PluginState) -> Result<(), NotebookError> {
    if !shared.turns_required() {
        return Ok(());
    }
    let now = state.clock.now();
    let pool = state.db.pool();
    let open = runtime::open_sessions(pool).await?;
    if open.is_empty() {
        return Ok(());
    }
    keep_reaping(pool, next_minute(now)).await?;
    for (user, lab) in open {
        if let Err(error) = reap_one(shared, state, (user, lab), now).await {
            tracing::warn!(%user, %error, "a GPU notebook could not be checked or stopped; it is tried again next minute");
        }
    }
    Ok(())
}

async fn reap_one(
    shared: &Shared,
    state: &PluginState,
    (user, lab): (Uuid, Uuid),
    now: OffsetDateTime,
) -> Result<(), NotebookError> {
    if shared.seats().holds_active(user, lab, now).await? {
        return Ok(());
    }
    let user = UserId::from_uuid(user);
    if let Some(hub) = shared.hub.as_ref() {
        hub.stop(&hub_name(user)?).await?;
    }
    runtime::stopped(state.db.pool(), user, now).await?;
    Ok(())
}

pub(crate) fn next_minute(now: OffsetDateTime) -> OffsetDateTime {
    now.replace_second(0)
        .and_then(|at| at.replace_nanosecond(0))
        .unwrap_or(now)
        .saturating_add(Duration::MINUTE)
}

pub(crate) async fn keep_reaping(pool: &PgPool, at: OffsetDateTime) -> Result<(), NotebookError> {
    let payload = serde_json::to_value(ReapGpu {})
        .map_err(|error| NotebookError::Upstream(error.to_string()))?;
    let key = format!("reap-{}", at.unix_timestamp());
    match studio_db::store::enqueue_job(
        pool,
        &NewJob {
            id: JobId::generate(),
            kind: ReapGpu::KIND,
            idempotency_key: &key,
            payload: &payload,
            max_attempts: ReapGpu::MAX_ATTEMPTS,
            run_at: at,
        },
    )
    .await
    {
        Ok(_) | Err(DbError::EnqueueRace { .. }) => Ok(()),
        Err(DbError::Query(error)) => Err(error.into()),
        Err(error) => Err(NotebookError::Upstream(error.to_string())),
    }
}
