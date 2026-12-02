use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::{Job, JobHandler, PluginState};
use time::OffsetDateTime;

use crate::domain;
use crate::fleet::Fleet;
use crate::service::{self, MonitoringError};

#[derive(Serialize, Deserialize)]
pub(crate) struct EvaluateAlerts {}

impl Job for EvaluateAlerts {
    const KIND: &'static str = "monitoring.evaluate_alerts";
}

pub(crate) fn evaluate_alerts(fleet: Fleet) -> JobHandler {
    JobHandler::new(move |_: EvaluateAlerts, state: PluginState| {
        let fleet = fleet.clone();
        async move { service::evaluate(&state, &fleet).await }
    })
}

pub(crate) async fn schedule_evaluation(
    executor: impl PgExecutor<'_>,
    at: OffsetDateTime,
) -> Result<(), MonitoringError> {
    let payload = serde_json::to_value(EvaluateAlerts {}).map_err(MonitoringError::Encode)?;
    let key = domain::evaluation_minute(at).unix_timestamp().to_string();
    studio_db::store::enqueue_job(
        executor,
        &NewJob {
            id: JobId::generate(),
            kind: EvaluateAlerts::KIND,
            idempotency_key: &key,
            payload: &payload,
            max_attempts: EvaluateAlerts::MAX_ATTEMPTS,
            run_at: at,
        },
    )
    .await?;
    Ok(())
}
