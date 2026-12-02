use std::error::Error;

use reqwest::StatusCode;
use serde_json::{Map, json};
use studio_extension::host::{EventPublication, HealthStatus, KvWrite, ScheduleRequest};
use studio_extension::{Approval, FakeHost, HostClient, HostError};

type TestResult = Result<(), Box<dyn Error>>;

fn approval(host_permissions: &[&str]) -> Approval {
    Approval {
        extension_id: "lab-feedback".to_owned(),
        version: "1.0.0".to_owned(),
        host_permissions: host_permissions
            .iter()
            .map(|&permission| permission.to_owned())
            .collect(),
        callbacks: vec!["weekly-digest".to_owned()],
    }
}

async fn granted_everything() -> Result<(FakeHost, HostClient), Box<dyn Error>> {
    let host = FakeHost::start(approval(&[
        "kv.read",
        "kv.write",
        "schedules.manage",
        "events.publish",
    ]))
    .await?;
    let client = HostClient::new(host.url(), host.installation_token())?;
    Ok((host, client))
}

fn refused_with(
    outcome: Result<impl std::fmt::Debug, HostError>,
    status: StatusCode,
    code: &str,
) -> TestResult {
    match outcome {
        Err(HostError::Problem {
            status: answered,
            code: answered_code,
            ..
        }) if answered == status && answered_code == code => Ok(()),
        other => Err(format!("expected {status} {code}, got {other:?}").into()),
    }
}

fn write(value: serde_json::Value, if_version: Option<i64>) -> KvWrite {
    KvWrite { value, if_version }
}

#[tokio::test]
async fn reports_health_installation_and_published_keys() -> TestResult {
    let (host, client) = granted_everything().await?;

    let health = client.get_health().await?;
    let installation = client.get_installation().await?;
    let keys = client.get_jwks().await?;

    assert_eq!(health.status, HealthStatus::Ok);
    assert_eq!(installation.extension_id, "lab-feedback");
    assert_eq!(installation.host_permissions.len(), 4);
    assert_eq!(keys.keys.len(), 1);
    assert_eq!(host.key_set_requests(), 1);
    Ok(())
}

#[tokio::test]
async fn stores_reads_pages_and_deletes_entries() -> TestResult {
    let (_host, client) = granted_everything().await?;

    let first = client
        .put_kv_entry("form:lab-1", &write(json!({"open": true}), Some(0)))
        .await?;
    let second = client
        .put_kv_entry("form:lab-1", &write(json!({"open": false}), Some(1)))
        .await?;
    client
        .put_kv_entry("form:lab-2", &write(json!(3), None))
        .await?;
    client
        .put_kv_entry("seen:delivery-1", &write(json!(true), None))
        .await?;
    let read = client.get_kv_entry("form:lab-1").await?;
    let page = client.list_kv_keys(Some("form:"), None, Some(1)).await?;
    let rest = client
        .list_kv_keys(Some("form:"), page.next_after.as_deref(), Some(1))
        .await?;
    client.delete_kv_entry("form:lab-1").await?;

    assert_eq!((first.version, second.version), (1, 2));
    assert_eq!(read.value, json!({"open": false}));
    assert_eq!(page.keys, ["form:lab-1"]);
    assert_eq!(rest.keys, ["form:lab-2"]);
    assert_eq!(rest.next_after, None);
    refused_with(
        client.get_kv_entry("form:lab-1").await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
}

#[tokio::test]
async fn refuses_a_write_at_a_stale_version() -> TestResult {
    let (_host, client) = granted_everything().await?;
    client
        .put_kv_entry("counter", &write(json!(1), None))
        .await?;
    client
        .put_kv_entry("counter", &write(json!(2), None))
        .await?;

    let stale = client
        .put_kv_entry("counter", &write(json!(3), Some(1)))
        .await;

    refused_with(stale, StatusCode::CONFLICT, "version_conflict")
}

#[tokio::test]
async fn refuses_a_value_larger_than_64_kib() -> TestResult {
    let (_host, client) = granted_everything().await?;

    let outcome = client
        .put_kv_entry("large", &write(json!("x".repeat(70_000)), None))
        .await;

    refused_with(outcome, StatusCode::PAYLOAD_TOO_LARGE, "value_too_large")
}

#[tokio::test]
async fn creates_lists_and_deletes_schedules() -> TestResult {
    let (_host, client) = granted_everything().await?;
    let mut payload = Map::new();
    payload.insert("cohort".to_owned(), json!("2026-cse"));

    let created = client
        .create_schedule(&ScheduleRequest {
            callback: "weekly-digest".to_owned(),
            cron: Some("0 6 * * 1".to_owned()),
            delay_seconds: None,
            payload: Some(payload.clone()),
        })
        .await?;
    let listed = client.list_schedules().await?;
    client.delete_schedule(created.id).await?;

    assert_eq!(listed.schedules, std::slice::from_ref(&created));
    assert_eq!(created.payload, payload);
    refused_with(
        client.delete_schedule(created.id).await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
}

#[tokio::test]
async fn refuses_a_schedule_with_both_cron_and_delay() -> TestResult {
    let (_host, client) = granted_everything().await?;

    let outcome = client
        .create_schedule(&ScheduleRequest {
            callback: "weekly-digest".to_owned(),
            cron: Some("0 6 * * 1".to_owned()),
            delay_seconds: Some(60),
            payload: None,
        })
        .await;

    refused_with(
        outcome,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_schedule",
    )
}

#[tokio::test]
async fn publishes_events_only_under_the_extension_id() -> TestResult {
    let (host, client) = granted_everything().await?;
    let event = EventPublication {
        r#type: "lab-feedback.form_closed".to_owned(),
        data: Map::new(),
    };

    client.publish_event(&event).await?;
    let foreign = client
        .publish_event(&EventPublication {
            r#type: "labs.lab_published".to_owned(),
            data: Map::new(),
        })
        .await;

    assert_eq!(host.published_events(), [event]);
    refused_with(
        foreign,
        StatusCode::UNPROCESSABLE_ENTITY,
        "foreign_event_type",
    )
}

#[tokio::test]
async fn refuses_a_wrong_installation_token() -> TestResult {
    let (host, _client) = granted_everything().await?;
    let impostor = HostClient::new(host.url(), "not-the-installation-token")?;

    refused_with(
        impostor.get_health().await,
        StatusCode::UNAUTHORIZED,
        "invalid_installation_token",
    )
}

#[tokio::test]
async fn refuses_a_call_outside_the_approved_host_permissions() -> TestResult {
    let host = FakeHost::start(approval(&["kv.read"])).await?;
    let client = HostClient::new(host.url(), host.installation_token())?;

    let outcome = client
        .put_kv_entry("form:lab-1", &write(json!(1), None))
        .await;

    refused_with(outcome, StatusCode::FORBIDDEN, "host_permission_required")
}
