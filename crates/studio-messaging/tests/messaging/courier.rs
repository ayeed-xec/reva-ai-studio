use axum::http::StatusCode;
use studio_messaging::config::{MessagingConfig, SmtpSecurity};
use studio_messaging::courier::Courier;
use studio_ports::notifier::{ChannelName, Notifier, NotifyError, Recipient};

use crate::support::{MailServer, RecipientReply, TeamsServer, TestResult, to_channel, to_person};

#[tokio::test]
async fn sends_email_by_smtp_and_channel_messages_by_teams() -> TestResult {
    let mail = MailServer::start(RecipientReply::Accept).await?;
    let teams = TeamsServer::start(StatusCode::OK).await?;
    let courier = Courier::from_config(
        &MessagingConfig {
            smtp: Some(mail.config()),
            teams: vec![teams.channel("gpu-operations")?],
        },
        reqwest::Client::new(),
    )?;

    courier.send(&to_person("asha.rao@example.org")?).await?;
    courier.send(&to_channel("gpu-operations")?).await?;

    assert_eq!(mail.received().len(), 1);
    assert_eq!(teams.cards().len(), 1);
    assert_eq!(
        courier
            .teams_channels()
            .iter()
            .map(ChannelName::as_str)
            .collect::<Vec<_>>(),
        ["gpu-operations"]
    );
    Ok(())
}

#[tokio::test]
async fn refuses_email_when_no_mail_server_is_configured() -> TestResult {
    let courier = Courier::from_config(&MessagingConfig::default(), reqwest::Client::new())?;

    let refused = courier.send(&to_person("asha.rao@example.org")?).await;

    assert!(matches!(
        &refused,
        Err(NotifyError::UnsupportedRecipient(Recipient::Email(_)))
    ));
    assert!(
        refused
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default()
            .contains("add it to the notifications settings")
    );
    Ok(())
}

#[test]
fn reads_the_mail_server_and_teams_channels_from_studio_toml() -> TestResult {
    let config: MessagingConfig = toml::from_str(
        r#"
        [smtp]
        host = "smtp.example.org"
        port = 587
        security = "starttls"
        sender = "REVA AI Studio <ai-studio@example.org>"
        credentials = { username = "ai-studio", password_file = "/etc/reva-studio/smtp_password" }

        [[teams]]
        channel = "gpu-operations"
        webhook_file = "/etc/reva-studio/teams/gpu-operations"
        "#,
    )?;

    let smtp = config.smtp.ok_or("the smtp table was not read")?;
    assert_eq!(smtp.port, 587);
    assert_eq!(smtp.security, SmtpSecurity::StartTls);
    assert_eq!(
        smtp.credentials.map(|credentials| credentials.username),
        Some("ai-studio".to_owned())
    );
    assert_eq!(config.teams.len(), 1);
    Ok(())
}

#[test]
fn names_an_unknown_key_in_the_notifications_table() {
    let error = toml::from_str::<MessagingConfig>("[smtp]\nhots = \"smtp.example.org\"\n")
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    assert!(error.contains("hots"), "{error}");
}
