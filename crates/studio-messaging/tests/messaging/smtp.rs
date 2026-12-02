use studio_messaging::config::{MessagingConfigError, SmtpCredentials};
use studio_messaging::smtp::SmtpMailer;
use studio_ports::contract::notifier::{NotifierFixture, run};
use studio_ports::identity::EmailAddress;
use studio_ports::notifier::{ChannelName, Notifier, NotifyError, Recipient};

use crate::support::{
    MailServer, RecipientReply, TestResult, closed_port, secret_file, to_channel, to_person,
};

#[tokio::test]
async fn delivers_a_plain_text_message_from_the_configured_sender() -> TestResult {
    let server = MailServer::start(RecipientReply::Accept).await?;
    let mailer = SmtpMailer::from_config(&server.config())?;

    mailer.send(&to_person("asha.rao@example.org")?).await?;

    let received = server.received();
    assert_eq!(received.len(), 1);
    let message = received.first().ok_or("no message arrived")?;
    assert!(message.contains("From: \"REVA AI Studio\" <ai-studio@example.org>"));
    assert!(message.contains("To: asha.rao@example.org"));
    assert!(message.contains("Subject: Booking confirmed"));
    assert!(message.contains("Content-Type: text/plain"));
    assert!(message.contains("S3, Thursday 14:00 to 16:00"));
    Ok(())
}

#[tokio::test]
async fn keeps_the_notifier_contract() -> TestResult {
    let server = MailServer::start(RecipientReply::Accept).await?;
    let mailer = SmtpMailer::from_config(&server.config())?;
    let fixture = NotifierFixture {
        deliverable: Recipient::Email(EmailAddress::new("lab-notices@example.org")?),
        undeliverable: Some(Recipient::Channel(ChannelName::new("gpu-operations")?)),
    };

    run(&mailer, &fixture).await?;
    Ok(())
}

#[tokio::test]
async fn reports_a_mailbox_the_server_refuses_as_rejected() -> TestResult {
    let server = MailServer::start(RecipientReply::NoSuchMailbox).await?;
    let mailer = SmtpMailer::from_config(&server.config())?;

    let refused = mailer.send(&to_person("left.reva@example.org")?).await;

    assert!(
        matches!(&refused, Err(NotifyError::Rejected(reason)) if reason.contains("No such mailbox")),
        "{refused:?}"
    );
    Ok(())
}

#[tokio::test]
async fn reports_a_server_asking_to_try_later_as_unavailable() -> TestResult {
    let server = MailServer::start(RecipientReply::TryLater).await?;
    let mailer = SmtpMailer::from_config(&server.config())?;

    let deferred = mailer.send(&to_person("asha.rao@example.org")?).await;

    assert!(
        matches!(deferred, Err(NotifyError::Unavailable(_))),
        "{deferred:?}"
    );
    Ok(())
}

#[tokio::test]
async fn reports_a_server_that_does_not_answer_as_unavailable() -> TestResult {
    let mut config = MailServer::start(RecipientReply::Accept).await?.config();
    config.port = closed_port().await?;
    let mailer = SmtpMailer::from_config(&config)?;

    let unreachable = mailer.send(&to_person("asha.rao@example.org")?).await;

    assert!(
        matches!(unreachable, Err(NotifyError::Unavailable(_))),
        "{unreachable:?}"
    );
    Ok(())
}

#[tokio::test]
async fn refuses_a_teams_channel() -> TestResult {
    let server = MailServer::start(RecipientReply::Accept).await?;
    let mailer = SmtpMailer::from_config(&server.config())?;

    let refused = mailer.send(&to_channel("gpu-operations")?).await;

    assert!(matches!(
        refused,
        Err(NotifyError::UnsupportedRecipient(Recipient::Channel(_)))
    ));
    assert_eq!(server.received().len(), 0);
    Ok(())
}

#[tokio::test]
async fn names_a_sender_that_is_not_a_mailbox() -> TestResult {
    let mut config = MailServer::start(RecipientReply::Accept).await?.config();
    config.sender = "ai-studio at example.org".to_owned();

    let error = SmtpMailer::from_config(&config).err();

    assert!(matches!(
        error,
        Some(MessagingConfigError::Sender { sender }) if sender == "ai-studio at example.org"
    ));
    Ok(())
}

#[tokio::test]
async fn names_the_password_file_it_cannot_read() -> TestResult {
    let mut config = MailServer::start(RecipientReply::Accept).await?.config();
    let password_file = secret_file("")?;
    config.credentials = Some(SmtpCredentials {
        username: "ai-studio".to_owned(),
        password_file: password_file.clone(),
    });

    let error = SmtpMailer::from_config(&config)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    assert!(error.starts_with("notifications.smtp.credentials.password_file"));
    assert!(error.contains(&password_file.display().to_string()));
    Ok(())
}
