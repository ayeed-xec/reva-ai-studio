use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_db::DbError;
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::events::NotificationRequested;
use studio_plugin::{Job, JobHandler, PluginState, UserId};
use time::{Duration, OffsetDateTime};

use crate::directory::Directory;
use crate::error::PlannerError;
use crate::seats::Step;
use crate::seats::store::{self, Moved};

pub const TURN_SOON: &str = "planner.turn_soon";

#[derive(Serialize, Deserialize)]
pub struct AdvanceSeats {}

impl Job for AdvanceSeats {
    const KIND: &'static str = "planner.advance_seats";
}

pub fn handler(directory: Arc<dyn Directory>) -> JobHandler {
    JobHandler::new(move |_: AdvanceSeats, state: PluginState| {
        let directory = Arc::clone(&directory);
        async move { run(&state, directory.as_ref()).await }
    })
}

async fn run(state: &PluginState, directory: &dyn Directory) -> Result<(), PlannerError> {
    let now = state.clock.now();
    let pool = state.db.pool();
    let moved = store::tick(pool, directory, now).await?;
    for change in &moved {
        tell(state, change);
    }
    if store::any_live(pool, now).await? {
        keep_ticking(pool, next_minute(now)).await?;
    }
    Ok(())
}

fn tell(state: &PluginState, change: &Moved) {
    let Some(user) = change.user else {
        return;
    };
    let topic = match change.step {
        Step::Notify => TURN_SOON,
        _ => return,
    };
    state.publish(&NotificationRequested {
        recipient: UserId::from_uuid(user),
        topic,
        reference: change.turn.to_string(),
        facts: BTreeMap::from([("starts_at", change.starts_at.to_string())]),
    });
}

pub fn next_minute(now: OffsetDateTime) -> OffsetDateTime {
    now.replace_second(0)
        .and_then(|at| at.replace_nanosecond(0))
        .unwrap_or(now)
        .saturating_add(Duration::MINUTE)
}

pub async fn keep_ticking(pool: &PgPool, at: OffsetDateTime) -> Result<(), PlannerError> {
    let payload = serde_json::to_value(AdvanceSeats {})
        .map_err(|error| PlannerError::Invalid(error.to_string()))?;
    let key = format!("seats-{}", at.unix_timestamp());
    match studio_db::store::enqueue_job(
        pool,
        &NewJob {
            id: JobId::generate(),
            kind: AdvanceSeats::KIND,
            idempotency_key: &key,
            payload: &payload,
            max_attempts: AdvanceSeats::MAX_ATTEMPTS,
            run_at: at,
        },
    )
    .await
    {
        Ok(_) | Err(DbError::EnqueueRace { .. }) => Ok(()),
        Err(error) => Err(error.into()),
    }
}
