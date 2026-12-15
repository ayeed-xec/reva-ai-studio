use std::time::Duration;

use async_trait::async_trait;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::message::{Attachment as MailAttachment, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use studio_auth::secret::SecretString;
use studio_ports::identity::EmailAddress;
use studio_ports::notifier::{Attachment, Notification, Notifier, NotifyError, Recipient};

use crate::config::{MessagingConfigError, SmtpConfig, SmtpSecurity};

const SMTP_TIMEOUT: Duration = Duration::from_secs(10);

pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    sender: Mailbox,
}

impl SmtpMailer {
    pub fn from_config(config: &SmtpConfig) -> Result<Self, MessagingConfigError> {
        let host = config.host.as_str();
        let unusable_host = |source| MessagingConfigError::SmtpHost {
            host: config.host.clone(),
            source,
        };
        let builder = match config.security {
            SmtpSecurity::StartTls => {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host).map_err(unusable_host)?
            }
            SmtpSecurity::Tls => {
                AsyncSmtpTransport::<Tokio1Executor>::relay(host).map_err(unusable_host)?
            }
            SmtpSecurity::Plain => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host),
        }
        .port(config.port)
        .timeout(Some(SMTP_TIMEOUT));
        let builder = match &config.credentials {
            Some(credentials) => {
                let password = SecretString::from_file(&credentials.password_file)
                    .map_err(MessagingConfigError::SmtpPassword)?;
                builder.credentials(Credentials::new(
                    credentials.username.clone(),
                    password.expose().to_owned(),
                ))
            }
            None => builder,
        };
        let sender = config
            .sender
            .parse()
            .map_err(|_| MessagingConfigError::Sender {
                sender: config.sender.clone(),
            })?;
        Ok(Self {
            transport: builder.build(),
            sender,
        })
    }

    fn message(
        &self,
        address: &EmailAddress,
        notification: &Notification,
        attachments: &[Attachment],
    ) -> Result<Message, NotifyError> {
        let to: Address = address.as_str().parse().map_err(|_| {
            NotifyError::Rejected(format!("{address} is not an address a mail server accepts"))
        })?;
        let builder = Message::builder()
            .from(self.sender.clone())
            .to(Mailbox::new(None, to))
            .subject(notification.subject.as_str());
        let built = if attachments.is_empty() {
            builder
                .header(ContentType::TEXT_PLAIN)
                .body(notification.body.clone())
        } else {
            let mut parts =
                MultiPart::mixed().singlepart(SinglePart::plain(notification.body.clone()));
            for attachment in attachments {
                let kind = ContentType::parse(&attachment.content_type).map_err(|_| {
                    NotifyError::Rejected(format!(
                        "{} is not a content type a mail server accepts",
                        attachment.content_type
                    ))
                })?;
                parts = parts.singlepart(
                    MailAttachment::new(attachment.file_name.clone())
                        .body(attachment.bytes.clone(), kind),
                );
            }
            builder.multipart(parts)
        };
        built.map_err(|error| {
            NotifyError::Rejected(format!(
                "the message to {address} could not be built: {error}"
            ))
        })
    }

    async fn deliver(
        &self,
        notification: &Notification,
        attachments: &[Attachment],
    ) -> Result<(), NotifyError> {
        let Recipient::Email(address) = &notification.recipient else {
            return Err(NotifyError::UnsupportedRecipient(
                notification.recipient.clone(),
            ));
        };
        let message = self.message(address, notification, attachments)?;
        self.transport
            .send(message)
            .await
            .map(drop)
            .map_err(|error| {
                let explanation = format!("the mail server answered: {error}");
                if error.is_permanent() {
                    NotifyError::Rejected(explanation)
                } else {
                    NotifyError::Unavailable(explanation)
                }
            })
    }
}

#[async_trait]
impl Notifier for SmtpMailer {
    async fn send(&self, notification: &Notification) -> Result<(), NotifyError> {
        self.deliver(notification, &[]).await
    }

    async fn send_with_attachments(
        &self,
        notification: &Notification,
        attachments: &[Attachment],
    ) -> Result<(), NotifyError> {
        self.deliver(notification, attachments).await
    }
}
