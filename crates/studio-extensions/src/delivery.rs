use std::time::Duration as Wait;

use axum::http::header::CONTENT_TYPE;
use serde_json::{Map, Value, json};
use studio_extension::webhook::{SIGNATURE_HEADER, TIMESTAMP_HEADER, webhook_signature};
use studio_plugin::events::teaching::{GradesReleased, LabPublished};
use studio_plugin::{Event, Subscription};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tokio::sync::watch;
use uuid::Uuid;

use crate::Extensions;
use crate::cron::Cron;
use crate::domain::{Installation, InstallationState};
use crate::error::ExtensionError;
use crate::store::{self, ClaimedDelivery};

const CLAIM_BATCH: i64 = 5;
const LEASE: Duration = Duration::minutes(2);
const DELIVERY_TIMEOUT: Wait = Wait::from_secs(10);
const HEALTH_TIMEOUT: Wait = Wait::from_secs(5);
const FIRST_RETRY: Duration = Duration::seconds(30);
const LONGEST_RETRY: Duration = Duration::hours(6);
const GIVE_UP_AFTER: Duration = Duration::days(3);
const DELIVERY_POLL: Wait = Wait::from_secs(2);
const HEALTH_POLL: Wait = Wait::from_secs(30);

pub fn forward_lab_published(extensions: Extensions) -> Subscription {
    Subscription::new(
        "extensions.forward_lab_published",
        move |event: LabPublished, _state| {
            let extensions = extensions.clone();
            async move {
                let mut data = Map::new();
                data.insert("lab_id".to_owned(), json!(event.lab));
                data.insert("title".to_owned(), json!(event.title));
                data.insert("assignment_id".to_owned(), json!(event.assignment));
                data.insert("batch_id".to_owned(), json!(event.batch));
                extensions
                    .publish(LabPublished::NAME, data)
                    .await
                    .map(|_| ())
            }
        },
    )
}

pub fn forward_grades_released(extensions: Extensions) -> Subscription {
    Subscription::new(
        "extensions.forward_grades_released",
        move |event: GradesReleased, _state| {
            let extensions = extensions.clone();
            async move {
                let mut data = Map::new();
                data.insert("assignment_id".to_owned(), json!(event.assignment));
                data.insert("batch_id".to_owned(), json!(event.batch));
                extensions
                    .publish(GradesReleased::NAME, data)
                    .await
                    .map(|_| ())
            }
        },
    )
}

impl Extensions {
    pub async fn publish(
        &self,
        event_type: &str,
        data: Map<String, Value>,
    ) -> Result<Uuid, ExtensionError> {
        let event = Uuid::now_v7();
        let now = self.0.clock.now();
        let mut transaction = self.0.pool.begin().await?;
        for installation in store::subscribers(&mut *transaction, event_type).await? {
            let Some(subscription) = installation
                .manifest
                .events
                .iter()
                .find(|subscription| subscription.event == event_type)
            else {
                continue;
            };
            let body = envelope(event, event_type, now, installation.id, &data)?;
            store::insert_delivery(
                &mut *transaction,
                installation.id,
                event,
                &subscription.path,
                &body,
                now,
            )
            .await?;
        }
        transaction.commit().await?;
        Ok(event)
    }

    pub async fn deliver_due(&self) -> Result<usize, ExtensionError> {
        let now = self.0.clock.now();
        let claimed = store::claim_deliveries(&self.0.pool, now, now + LEASE, CLAIM_BATCH).await?;
        for delivery in &claimed {
            self.attempt(delivery).await?;
        }
        Ok(claimed.len())
    }

    pub async fn poll_health(&self) -> Result<(), ExtensionError> {
        for installation in self
            .installations()
            .await?
            .into_iter()
            .filter(|installation| installation.state == InstallationState::On)
        {
            let responded = self
                .0
                .http
                .get(format!("{}/healthz", installation.manifest.base_url))
                .timeout(HEALTH_TIMEOUT)
                .send()
                .await
                .is_ok_and(|answer| answer.status().is_success());
            store::record_poll(&self.0.pool, installation.id, responded, self.0.clock.now())
                .await?;
        }
        Ok(())
    }

    pub async fn run_schedules(&self) -> Result<(), ExtensionError> {
        let now = self.0.clock.now();
        for installation in self
            .installations()
            .await?
            .into_iter()
            .filter(Installation::is_available)
        {
            for schedule in &installation.manifest.schedules {
                let Some(cron) = Cron::parse(&schedule.cron) else {
                    continue;
                };
                let mut transaction = self.0.pool.begin().await?;
                let after = store::ran_through(&mut *transaction, installation.id, &schedule.name)
                    .await?
                    .or(installation.approved_at)
                    .unwrap_or(now);
                if let Some(slot) = cron.latest_due(after, now, self.0.schedule_offset) {
                    let event = Uuid::now_v7();
                    let mut data = Map::new();
                    data.insert("scheduled_for".to_owned(), json!(rfc3339(slot)));
                    let body = envelope(
                        event,
                        &format!("schedule.{}", schedule.name),
                        now,
                        installation.id,
                        &data,
                    )?;
                    store::insert_delivery(
                        &mut *transaction,
                        installation.id,
                        event,
                        &schedule.path,
                        &body,
                        now,
                    )
                    .await?;
                }
                store::set_ran_through(&mut *transaction, installation.id, &schedule.name, now)
                    .await?;
                transaction.commit().await?;
            }
        }
        Ok(())
    }

    pub async fn run(self, mut shutdown: watch::Receiver<bool>) {
        let mut deliveries = tokio::time::interval(DELIVERY_POLL);
        let mut checks = tokio::time::interval(HEALTH_POLL);
        while !*shutdown.borrow() {
            tokio::select! {
                _ = deliveries.tick() => {
                    if let Err(error) = self.deliver_due().await {
                        tracing::error!(%error, "extension webhook delivery failed");
                    }
                }
                _ = checks.tick() => {
                    if let Err(error) = self.poll_health().await {
                        tracing::error!(%error, "extension health polling failed");
                    }
                    if self.is_on() && let Err(error) = self.run_schedules().await {
                        tracing::error!(%error, "extension schedules failed");
                    }
                }
                _ = shutdown.changed() => {}
            }
        }
    }

    async fn attempt(&self, delivery: &ClaimedDelivery) -> Result<(), ExtensionError> {
        let now = self.0.clock.now();
        let timestamp = now.unix_timestamp();
        let secret = self.0.secrets.webhook_secret(delivery.installation_id);
        let status = self
            .0
            .http
            .post(format!("{}{}", delivery.base_url, delivery.path))
            .header(CONTENT_TYPE, "application/json")
            .header(TIMESTAMP_HEADER, timestamp.to_string())
            .header(
                SIGNATURE_HEADER,
                webhook_signature(&secret, timestamp, delivery.body.as_bytes()),
            )
            .timeout(DELIVERY_TIMEOUT)
            .body(delivery.body.clone())
            .send()
            .await
            .ok()
            .map(|answer| answer.status());
        let code = status.and_then(|status| i16::try_from(status.as_u16()).ok());
        let (delivered, retry, abandoned) = if status.is_some_and(|status| status.is_success()) {
            (Some(now), None, None)
        } else if now - delivery.created_at >= GIVE_UP_AFTER {
            (None, None, Some(now))
        } else {
            (None, Some(now + backoff(delivery.attempts)), None)
        };
        store::finish_delivery(&self.0.pool, delivery.id, code, delivered, retry, abandoned).await
    }
}

fn backoff(attempts: i32) -> Duration {
    let doublings = u32::try_from(attempts.saturating_sub(1))
        .unwrap_or_default()
        .min(10);
    let wait = FIRST_RETRY * 2_i32.pow(doublings);
    wait.min(LONGEST_RETRY)
}

fn rfc3339(at: OffsetDateTime) -> String {
    at.replace_nanosecond(0)
        .unwrap_or(at)
        .format(&Rfc3339)
        .unwrap_or_default()
}

fn envelope(
    event: Uuid,
    event_type: &str,
    occurred_at: OffsetDateTime,
    installation: Uuid,
    data: &Map<String, Value>,
) -> Result<String, ExtensionError> {
    Ok(serde_json::to_string(&json!({
        "id": event,
        "type": event_type,
        "occurred_at": rfc3339(occurred_at),
        "installation_id": installation,
        "data": data,
    }))?)
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::backoff;

    #[test]
    fn doubles_the_wait_from_thirty_seconds_up_to_six_hours() {
        assert_eq!(backoff(1), Duration::seconds(30));
        assert_eq!(backoff(2), Duration::minutes(1));
        assert_eq!(backoff(4), Duration::minutes(4));
        assert_eq!(backoff(20), Duration::hours(6));
    }
}
