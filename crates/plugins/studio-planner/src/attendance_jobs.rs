use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_db::DbError;
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::{Job, JobHandler, PluginState};
use time::{Duration, OffsetDateTime};

use crate::directory::Directory;
use crate::error::PlannerError;
use crate::live::store as live;
use crate::service::{self, Ctx};

pub const EVERY_MINUTES: i64 = 5;
pub const LABS_PER_RUN: i64 = 50;

#[derive(Serialize, Deserialize)]
pub struct MarkAttendance {}

impl Job for MarkAttendance {
    const KIND: &'static str = "planner.mark_attendance";
}

pub fn handler(directory: Arc<dyn Directory>) -> JobHandler {
    JobHandler::new(move |_: MarkAttendance, state: PluginState| {
        let directory = Arc::clone(&directory);
        async move {
            let now = state.clock.now();
            let ctx = Ctx {
                pool: state.db.pool(),
                directory: directory.as_ref(),
            };
            let after = finalise_after(&service::settings(ctx).await?);
            if live::any_unmarked(state.db.pool(), after).await? {
                keep_marking(state.db.pool(), next_slot(now)).await?;
            }
            run(state.db.pool(), directory.as_ref(), now).await?;
            Ok::<(), PlannerError>(())
        }
    })
}

pub async fn run(
    pool: &PgPool,
    directory: &dyn Directory,
    now: OffsetDateTime,
) -> Result<u32, PlannerError> {
    let ctx = Ctx { pool, directory };
    let after = finalise_after(&service::settings(ctx).await?);
    let mut finalised = 0_u32;
    for id in live::labs_to_mark(pool, now, LABS_PER_RUN, after).await? {
        let marked = live::mark(ctx, id, now, after).await;
        if let Err(error) = live::record_attempt(pool, id, now, marked.is_err()).await {
            tracing::error!(%error, reservation = %id, "the attendance attempt could not be recorded for one lab");
        }
        match marked {
            Ok(true) => finalised = finalised.saturating_add(1),
            Ok(false) => {}
            Err(error) => {
                tracing::error!(%error, reservation = %id, "attendance could not be marked for one lab");
            }
        }
    }
    Ok(finalised)
}

fn finalise_after(settings: &crate::settings::PlannerSettings) -> Duration {
    Duration::minutes(i64::from(settings.attendance_final_after_minutes))
}

pub fn next_slot(now: OffsetDateTime) -> OffsetDateTime {
    let seconds = EVERY_MINUTES * 60;
    let start = now.unix_timestamp() - now.unix_timestamp().rem_euclid(seconds);
    OffsetDateTime::from_unix_timestamp(start + seconds).unwrap_or(now)
}

pub async fn keep_marking(pool: &PgPool, at: OffsetDateTime) -> Result<(), PlannerError> {
    let payload = serde_json::to_value(MarkAttendance {})
        .map_err(|error| PlannerError::Invalid(error.to_string()))?;
    let key = format!("attendance-{}", at.unix_timestamp());
    match studio_db::store::enqueue_job(
        pool,
        &NewJob {
            id: JobId::generate(),
            kind: MarkAttendance::KIND,
            idempotency_key: &key,
            payload: &payload,
            max_attempts: MarkAttendance::MAX_ATTEMPTS,
            run_at: at,
        },
    )
    .await
    {
        Ok(_) | Err(DbError::EnqueueRace { .. }) => Ok(()),
        Err(error) => Err(error.into()),
    }
}
