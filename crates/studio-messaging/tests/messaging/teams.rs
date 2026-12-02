use axum::http::StatusCode;
use studio_messaging::config::{MessagingConfigError, TeamsChannelConfig};
use studio_messaging::teams::TeamsWebhooks;
use studio_ports::contract::notifier::{NotifierFixture, run};
use studio_ports::identity::EmailAddress;
use studio_ports::notifier::{ChannelName, Notifier, NotifyError, Recipient};

use crate::support::{TeamsServer, TestResult, closed_port, secret_file, to_channel, to_person};

fn webhooks(channels: &[TeamsChannelConfig]) -> Result<TeamsWebhooks, MessagingConfigError> {
    TeamsWebhooks::from_config(channels, reqwest::Client::new())
}

#[tokio::test]
async fn posts_an_adaptive_card_with_the_subject_and_body() -> TestResult {
    let teams = TeamsServer::start(StatusCode::ACCEPTED).await?;
    let hooks = webhooks(&[teams.channel("gpu-operations")?])?;

    hooks.send(&to_channel("gpu-operations")?).await?;

    let cards = teams.cards();
    assert_eq!(cards.len(), 1);
    let card = cards.first().ok_or("no card arrived")?;
    let attachment = &card["attachments"][0];
    assert_eq!(
        attachment["contentType"],
        "application/vnd.microsoft.card.adaptive"
    );
    assert_eq!(
        attachment["content"]["body"][0]["text"],
        "Drift on worker-1"
    );
    assert_eq!(
        attachment["content"]["body"][1]["text"],
        "A pod runs on R2 without a booking."
    );
    Ok(())
}

#[tokio::test]
async fn keeps_the_notifier_contract() -> TestResult {
    let teams = TeamsServer::start(StatusCode::OK).await?;
    let hooks = webhooks(&[teams.channel("gpu-operations")?])?;
    let fixture = NotifierFixture {
        deliverable: Recipient::Channel(ChannelName::new("gpu-operations")?),
        undeliverable: Some(Recipient::Email(EmailAddress::new(
            "lab-notices@example.org",
        )?)),
    };

    run(&hooks, &fixture).await?;
    Ok(())
}

#[tokio::test]
async fn refuses_a_channel_without_a_webhook() -> TestResult {
    let teams = TeamsServer::start(StatusCode::OK).await?;
    let hooks = webhooks(&[teams.channel("gpu-operations")?])?;

    let refused = hooks.send(&to_channel("faculty-ai")?).await;

    assert!(matches!(
        refused,
        Err(NotifyError::UnsupportedRecipient(Recipient::Channel(channel))) if channel.as_str() == "faculty-ai"
    ));
    assert_eq!(teams.cards().len(), 0);
    Ok(())
}

#[tokio::test]
async fn asks_for_a_retry_when_teams_is_busy_or_down() -> TestResult {
    for status in [
        StatusCode::TOO_MANY_REQUESTS,
        StatusCode::SERVICE_UNAVAILABLE,
    ] {
        let teams = TeamsServer::start(status).await?;
        let hooks = webhooks(&[teams.channel("gpu-operations")?])?;

        let answer = hooks.send(&to_channel("gpu-operations")?).await;

        assert!(
            matches!(&answer, Err(NotifyError::Unavailable(reason)) if reason.contains(status.as_str())),
            "{answer:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn reports_a_deleted_webhook_as_rejected() -> TestResult {
    let teams = TeamsServer::start(StatusCode::NOT_FOUND).await?;
    let hooks = webhooks(&[teams.channel("gpu-operations")?])?;

    let answer = hooks.send(&to_channel("gpu-operations")?).await;

    assert!(
        matches!(&answer, Err(NotifyError::Rejected(reason)) if reason.contains("webhook still exists")),
        "{answer:?}"
    );
    Ok(())
}

#[tokio::test]
async fn keeps_the_webhook_address_out_of_errors() -> TestResult {
    let webhook = format!(
        "http://127.0.0.1:{}/webhook/gpu-operations-signature",
        closed_port().await?
    );
    let hooks = webhooks(&[TeamsChannelConfig {
        channel: "gpu-operations".to_owned(),
        webhook_file: secret_file(&webhook)?,
    }])?;

    let answer = hooks.send(&to_channel("gpu-operations")?).await;

    let Err(NotifyError::Unavailable(reason)) = answer else {
        return Err(format!("expected Unavailable, got {answer:?}").into());
    };
    assert!(!reason.contains("signature"), "{reason}");
    Ok(())
}

#[test]
fn refuses_a_webhook_that_is_not_https() -> TestResult {
    let error = webhooks(&[TeamsChannelConfig {
        channel: "gpu-operations".to_owned(),
        webhook_file: secret_file("http://example.org/webhook/gpu-operations-signature")?,
    }])
    .err();

    assert!(matches!(
        error,
        Some(MessagingConfigError::WebhookUrl { channel }) if channel == "gpu-operations"
    ));
    Ok(())
}

#[test]
fn refuses_a_channel_listed_twice() -> TestResult {
    let webhook = secret_file("https://example.org/webhook/gpu-operations-signature")?;
    let entry = || TeamsChannelConfig {
        channel: "gpu-operations".to_owned(),
        webhook_file: webhook.clone(),
    };

    let error = webhooks(&[entry(), entry()]).err();

    assert!(matches!(
        error,
        Some(MessagingConfigError::DuplicateChannel { channel }) if channel == "gpu-operations"
    ));
    Ok(())
}

#[test]
fn refuses_a_channel_name_studio_toml_cannot_key() -> TestResult {
    let error = webhooks(&[TeamsChannelConfig {
        channel: "GPU Operations".to_owned(),
        webhook_file: secret_file("https://example.org/webhook/gpu-operations-signature")?,
    }])
    .err();

    assert!(matches!(error, Some(MessagingConfigError::ChannelName(_))));
    Ok(())
}

#[tokio::test]
async fn refuses_an_email_address() -> TestResult {
    let teams = TeamsServer::start(StatusCode::OK).await?;
    let hooks = webhooks(&[teams.channel("gpu-operations")?])?;

    let refused = hooks.send(&to_person("asha.rao@example.org")?).await;

    assert!(matches!(
        refused,
        Err(NotifyError::UnsupportedRecipient(Recipient::Email(_)))
    ));
    Ok(())
}
