use async_trait::async_trait;
use studio_ports::notifier::{
    Attachment, ChannelName, Notification, Notifier, NotifyError, Recipient,
};

use crate::config::{MessagingConfig, MessagingConfigError};
use crate::smtp::SmtpMailer;
use crate::teams::TeamsWebhooks;

pub struct Courier {
    mail: Option<SmtpMailer>,
    teams: TeamsWebhooks,
}

impl Courier {
    pub fn from_config(
        config: &MessagingConfig,
        http: reqwest::Client,
    ) -> Result<Self, MessagingConfigError> {
        Ok(Self {
            mail: config
                .smtp
                .as_ref()
                .map(SmtpMailer::from_config)
                .transpose()?,
            teams: TeamsWebhooks::from_config(&config.teams, http)?,
        })
    }

    pub fn sends_mail(&self) -> bool {
        self.mail.is_some()
    }

    pub fn teams_channels(&self) -> Vec<ChannelName> {
        self.teams.channels().cloned().collect()
    }
}

#[async_trait]
impl Notifier for Courier {
    async fn send(&self, notification: &Notification) -> Result<(), NotifyError> {
        match (&notification.recipient, &self.mail) {
            (Recipient::Email(_), Some(mail)) => mail.send(notification).await,
            (Recipient::Email(_), None) => Err(NotifyError::UnsupportedRecipient(
                notification.recipient.clone(),
            )),
            (Recipient::Channel(_), _) => self.teams.send(notification).await,
        }
    }

    async fn send_with_attachments(
        &self,
        notification: &Notification,
        attachments: &[Attachment],
    ) -> Result<(), NotifyError> {
        match (&notification.recipient, &self.mail) {
            (Recipient::Email(_), Some(mail)) => {
                mail.send_with_attachments(notification, attachments).await
            }
            _ => self.send(notification).await,
        }
    }
}
