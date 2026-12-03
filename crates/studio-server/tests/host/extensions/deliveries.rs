use std::error::Error;
use std::time::Duration;

use serde_json::json;
use studio_extension::webhook::{
    SIGNATURE_HEADER, TIMESTAMP_HEADER, WebhookReceiver, WebhookRejection,
};
use studio_plugin::UserId;
use studio_plugin::events::teaching::{GradesReleased, LabPublished};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Installed, Seen, installed};
use crate::support::TestResult;

const PATH: &str = "/events/labs-published";
const ASSIGNMENT: Uuid = Uuid::from_u128(0xa1);
const BATCH: Uuid = Uuid::from_u128(0xb1);

async fn publish_lab(installed: &Installed) -> Result<(), Box<dyn Error>> {
    installed.host.state.publish(&LabPublished {
        assignment: ASSIGNMENT,
        lab: Uuid::nil(),
        batch: BATCH,
        version: 1,
        title: "Tokenisers".to_owned(),
        checks_key: "labs/tokenisers/v1/checks.py".to_owned(),
        opens_at: OffsetDateTime::UNIX_EPOCH,
        due_at: OffsetDateTime::UNIX_EPOCH,
        published_by: UserId::from_uuid(Uuid::nil()),
    });
    queued(installed).await
}

async fn queued(installed: &Installed) -> Result<(), Box<dyn Error>> {
    for _ in 0..100 {
        let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM extension_deliveries")
            .fetch_one(installed.host.pool())
            .await?;
        if queued > 0 {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Err("the event never reached the outbox".into())
}

fn header<'a>(seen: &'a Seen, name: &str) -> Option<&'a str> {
    seen.headers.get(name).and_then(|value| value.to_str().ok())
}

#[tokio::test]
async fn a_published_lab_arrives_signed_and_the_sdk_rejects_a_forged_or_old_copy() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    publish_lab(&installed).await?;

    let delivered = installed.extensions.deliver_due().await?;
    let seen = installed.running.fixture.take(PATH);
    let webhook = seen.first().ok_or("the extension received no webhook")?;
    let receiver = WebhookReceiver::new(&installed.webhook_secret);
    let (timestamp, signature) = (
        header(webhook, TIMESTAMP_HEADER),
        header(webhook, SIGNATURE_HEADER),
    );
    let delivery = receiver.verify(timestamp, signature, &webhook.body, installed.now())?;
    let mut forged = webhook.body.to_vec();
    forged.extend_from_slice(b" ");
    let old = installed.now() + 301;

    assert_eq!(delivered, 1);
    assert_eq!(delivery.event_type, "labs.published");
    assert_eq!(delivery.installation_id, installed.installation_id);
    assert_eq!(delivery.data["title"], "Tokenisers");
    assert_eq!(delivery.data["lab_id"], Uuid::nil().to_string());
    assert_eq!(delivery.data["assignment_id"], ASSIGNMENT.to_string());
    assert_eq!(delivery.data["batch_id"], BATCH.to_string());
    assert_eq!(
        receiver
            .verify(timestamp, signature, &forged, installed.now())
            .err(),
        Some(WebhookRejection::BadSignature)
    );
    assert_eq!(
        receiver
            .verify(timestamp, signature, &webhook.body, old)
            .err(),
        Some(WebhookRejection::TimestampOutsideTolerance)
    );
    assert_eq!(
        WebhookReceiver::new("another installation's secret")
            .verify(timestamp, signature, &webhook.body, installed.now())
            .err(),
        Some(WebhookRejection::BadSignature)
    );
    Ok(())
}

#[tokio::test]
async fn released_grades_arrive_with_the_publication_and_its_batch() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    installed.host.state.publish(&GradesReleased {
        assignment: ASSIGNMENT,
        batch: BATCH,
        released_by: UserId::from_uuid(Uuid::nil()),
    });
    queued(&installed).await?;

    let delivered = installed.extensions.deliver_due().await?;
    let seen = installed.running.fixture.take("/events/grades-released");
    let webhook = seen.first().ok_or("the extension received no webhook")?;
    let delivery = WebhookReceiver::new(&installed.webhook_secret).verify(
        header(webhook, TIMESTAMP_HEADER),
        header(webhook, SIGNATURE_HEADER),
        &webhook.body,
        installed.now(),
    )?;

    assert_eq!(delivered, 1);
    assert_eq!(delivery.event_type, "grading.released");
    assert_eq!(
        serde_json::Value::Object(delivery.data),
        json!({ "assignment_id": ASSIGNMENT, "batch_id": BATCH })
    );
    Ok(())
}

#[tokio::test]
async fn retries_a_refused_delivery_with_backoff_and_the_same_event_id() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    installed.running.fixture.answer_webhooks_with(500);
    publish_lab(&installed).await?;

    let first = installed.extensions.deliver_due().await?;
    let too_soon = installed.extensions.deliver_due().await?;
    installed.running.fixture.answer_webhooks_with(200);
    installed.host.clock.advance(time::Duration::seconds(30));
    let retried = installed.extensions.deliver_due().await?;
    let settled = installed.extensions.deliver_due().await?;
    let attempts = installed.running.fixture.take(PATH);
    let ids: Vec<serde_json::Value> = attempts
        .iter()
        .map(|seen| {
            serde_json::from_slice::<serde_json::Value>(&seen.body).map(|body| body["id"].clone())
        })
        .collect::<Result<_, _>>()?;

    assert_eq!((first, too_soon, retried, settled), (1, 0, 1, 0));
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1]);
    Ok(())
}

#[tokio::test]
async fn deliveries_wait_while_the_extension_is_unavailable() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    installed.running.fixture.set_healthy(false);
    for _ in 0..3 {
        installed.extensions.poll_health().await?;
    }
    publish_lab(&installed).await?;

    let while_down = installed.extensions.deliver_due().await?;
    installed.running.fixture.set_healthy(true);
    installed.extensions.poll_health().await?;
    let once_back = installed.extensions.deliver_due().await?;

    assert_eq!((while_down, once_back), (0, 1));
    Ok(())
}

#[tokio::test]
async fn runs_a_schedule_once_per_due_time_and_once_after_missed_runs() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    let clock = &installed.host.clock;

    clock.advance(time::Duration::minutes(5));
    installed.extensions.run_schedules().await?;
    installed.extensions.run_schedules().await?;
    installed.extensions.deliver_due().await?;
    let on_time = installed.running.fixture.take("/schedules/digest");
    installed.running.fixture.set_healthy(false);
    for _ in 0..3 {
        installed.extensions.poll_health().await?;
    }
    clock.advance(time::Duration::minutes(30));
    installed.extensions.run_schedules().await?;
    installed.running.fixture.set_healthy(true);
    installed.extensions.poll_health().await?;
    installed.extensions.run_schedules().await?;
    while installed.extensions.deliver_due().await? > 0 {}
    let caught_up = installed.running.fixture.take("/schedules/digest");
    let body: serde_json::Value = serde_json::from_slice(
        &caught_up
            .first()
            .ok_or("no catch-up run was delivered")?
            .body,
    )?;

    assert_eq!(on_time.len(), 1);
    assert_eq!(caught_up.len(), 1);
    assert_eq!(body["type"], "schedule.digest");
    assert!(body["data"]["scheduled_for"].as_str().is_some());
    Ok(())
}
