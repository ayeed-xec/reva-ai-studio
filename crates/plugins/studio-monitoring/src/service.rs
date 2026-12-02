use studio_db::DbError;
use studio_plugin::{PluginState, UserId};
use time::OffsetDateTime;

use crate::domain::{self, AlertId, Change, OpenAlert};
use crate::fleet::Fleet;
use crate::jobs;
use crate::store::{self, AlertRow, NewAlert};

#[derive(Debug, thiserror::Error)]
pub(crate) enum MonitoringError {
    #[error("the monitoring tables could not be used: {0}")]
    Store(#[from] DbError),
    #[error("no alert has the id {0:?}")]
    UnknownAlert(AlertId),
    #[error("alert {0:?} has already resolved")]
    Resolved(AlertId),
    #[error("the alert evaluation job could not be encoded: {0}")]
    Encode(serde_json::Error),
}

impl From<sqlx::Error> for MonitoringError {
    fn from(error: sqlx::Error) -> Self {
        Self::Store(DbError::from(error))
    }
}

pub(crate) struct FiringAlerts {
    pub(crate) checked_at: Option<OffsetDateTime>,
    pub(crate) alerts: Vec<AlertRow>,
}

pub(crate) async fn evaluate(state: &PluginState, fleet: &Fleet) -> Result<(), MonitoringError> {
    let checked = fleet.observations().await;
    let now = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    let open: Vec<OpenAlert> = store::firing_alerts(&mut *transaction)
        .await?
        .into_iter()
        .map(|alert| OpenAlert {
            id: alert.id,
            rule: alert.rule,
            subject: alert.subject,
        })
        .collect();
    for change in domain::changes(&open, &checked.observations) {
        apply(&mut transaction, change, now).await?;
    }
    for rule in checked.rules {
        store::record_check(&mut *transaction, rule, now).await?;
    }
    jobs::schedule_evaluation(&mut *transaction, domain::next_evaluation(now)).await?;
    transaction.commit().await?;
    Ok(())
}

pub(crate) async fn keep_evaluating(state: &PluginState) -> Result<(), MonitoringError> {
    match jobs::schedule_evaluation(state.db.pool(), state.clock.now()).await {
        Err(MonitoringError::Store(DbError::EnqueueRace { .. })) | Ok(()) => Ok(()),
        Err(error) => Err(error),
    }
}

pub(crate) async fn firing(state: &PluginState) -> Result<FiringAlerts, MonitoringError> {
    let pool = state.db.pool();
    Ok(FiringAlerts {
        checked_at: store::last_check(pool).await?,
        alerts: store::firing_alerts(pool).await?,
    })
}

pub(crate) async fn acknowledge(
    state: &PluginState,
    id: AlertId,
    by: UserId,
) -> Result<AlertRow, MonitoringError> {
    let mut transaction = state.db.pool().begin().await?;
    let alert = store::alert_for_update(&mut *transaction, id)
        .await?
        .ok_or(MonitoringError::UnknownAlert(id))?;
    if alert.resolved_at.is_some() {
        return Err(MonitoringError::Resolved(id));
    }
    let alert =
        store::acknowledge_alert(&mut *transaction, id, by.as_uuid(), state.clock.now()).await?;
    transaction.commit().await?;
    Ok(alert)
}

async fn apply(
    transaction: &mut sqlx::PgConnection,
    change: Change,
    now: OffsetDateTime,
) -> Result<(), MonitoringError> {
    match change {
        Change::Fire {
            rule,
            subject,
            value,
        } => {
            store::insert_alert(
                transaction,
                &NewAlert {
                    id: AlertId::generate(),
                    rule,
                    subject: &subject,
                    threshold: rule.threshold(),
                    value,
                    at: now,
                },
            )
            .await?;
        }
        Change::Persist { id, value } => store::persist_alert(transaction, id, value, now).await?,
        Change::Resolve { id } => store::resolve_alert(transaction, id, now).await?,
    }
    Ok(())
}
