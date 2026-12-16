use std::sync::Arc;

use serde::{Deserialize, Serialize};
use studio_db::DbError;
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::{Job, JobHandler, PluginState};
use studio_ports::inference::{InferenceBackend, InferenceError};
use time::{Duration, OffsetDateTime};

use crate::filter::IST;
use crate::{store, summary, weekly};

const EVERY: Duration = Duration::minutes(15);
const BACKFILL_DAYS: i64 = 400;
const REVISIT_DAYS: i64 = 7;

#[derive(Debug, thiserror::Error)]
pub(crate) enum InsightsError {
    #[error("the insights tables could not be used: {0}")]
    Store(#[from] sqlx::Error),
    #[error("an insights job could not be queued: {0}")]
    Queue(#[from] DbError),
    #[error("an insights job could not be encoded: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("the researcher model could not write the weekly summary: {0}")]
    Inference(#[from] InferenceError),
    #[error("{0}")]
    Invalid(String),
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Refresh {}

impl Job for Refresh {
    const KIND: &'static str = "insights.refresh";
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Summarise {
    pub(crate) week: String,
}

impl Job for Summarise {
    const KIND: &'static str = "insights.summarise";
}

#[derive(Serialize, Deserialize)]
pub(crate) struct MailReports {
    pub(crate) week: String,
}

impl Job for MailReports {
    const KIND: &'static str = "insights.mail_weekly_reports";
}

fn slot(at: OffsetDateTime) -> OffsetDateTime {
    let seconds = EVERY.whole_seconds();
    let start = at.unix_timestamp() - at.unix_timestamp().rem_euclid(seconds);
    OffsetDateTime::from_unix_timestamp(start).unwrap_or(at)
}

async fn enqueue<J: Job>(
    state: &PluginState,
    job: &J,
    key: &str,
    run_at: OffsetDateTime,
) -> Result<(), InsightsError> {
    let payload = serde_json::to_value(job)?;
    let queued = studio_db::store::enqueue_job(
        state.db.pool(),
        &NewJob {
            id: JobId::generate(),
            kind: J::KIND,
            idempotency_key: key,
            payload: &payload,
            max_attempts: J::MAX_ATTEMPTS,
            run_at,
        },
    )
    .await;
    match queued {
        Ok(_) | Err(DbError::EnqueueRace { .. }) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

async fn schedule(state: &PluginState, at: OffsetDateTime) -> Result<(), InsightsError> {
    let slot = slot(at);
    enqueue(state, &Refresh {}, &slot.unix_timestamp().to_string(), slot).await
}

pub(crate) async fn keep_refreshing(state: &PluginState) -> Result<(), InsightsError> {
    schedule(state, state.clock.now()).await
}

pub(crate) async fn refresh(state: &PluginState) -> Result<(), InsightsError> {
    let now = state.clock.now();
    schedule(state, now + EVERY).await?;
    let pool = state.db.pool();
    let today = now.to_offset(IST).date();
    let back = match store::refreshed_at(pool).await? {
        None => BACKFILL_DAYS,
        Some(_) => REVISIT_DAYS,
    };
    store::refresh(pool, today.saturating_sub(Duration::days(back)), now).await?;
    let week = summary::last_full_week(today);
    enqueue(
        state,
        &MailReports {
            week: week.to_string(),
        },
        &week.to_string(),
        now,
    )
    .await?;
    if !store::has_summary(pool, week).await? {
        enqueue(
            state,
            &Summarise {
                week: week.to_string(),
            },
            &format!("{week}:{today}"),
            now,
        )
        .await?;
    }
    Ok(())
}

pub(crate) fn handlers(
    inference: &Arc<dyn InferenceBackend>,
    records: &crate::analytics::Records,
) -> Vec<JobHandler> {
    let inference = Arc::clone(inference);
    let records = Arc::clone(records);
    vec![
        JobHandler::new(|_: Refresh, state: PluginState| async move { refresh(&state).await }),
        JobHandler::new(move |job: Summarise, state: PluginState| {
            let inference = Arc::clone(&inference);
            async move { summary::write(&state, inference.as_ref(), &job.week).await }
        }),
        JobHandler::new(move |job: MailReports, state: PluginState| {
            let records = Arc::clone(&records);
            async move { weekly::mail(&state, &records, &job.week).await }
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refreshes_line_up_on_quarter_hours() -> Result<(), Box<dyn std::error::Error>> {
        let at = OffsetDateTime::parse(
            "2026-12-04T10:44:59Z",
            &time::format_description::well_known::Rfc3339,
        )?;
        assert_eq!(slot(at).to_string(), "2026-12-04 10:30:00.0 +00:00:00");
        assert_eq!(
            slot(at + EVERY).to_string(),
            "2026-12-04 10:45:00.0 +00:00:00"
        );
        Ok(())
    }
}
