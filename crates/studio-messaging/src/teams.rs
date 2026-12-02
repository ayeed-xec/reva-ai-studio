use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::StatusCode;
use serde_json::{Value, json};
use studio_auth::secret::SecretString;
use studio_ports::notifier::{ChannelName, Notification, Notifier, NotifyError, Recipient};
use url::{Host, Url};

use crate::config::{MessagingConfigError, TeamsChannelConfig};

const TEAMS_TIMEOUT: Duration = Duration::from_secs(10);

pub struct TeamsWebhooks {
    http: reqwest::Client,
    hooks: BTreeMap<ChannelName, Url>,
}

impl TeamsWebhooks {
    pub fn from_config(
        channels: &[TeamsChannelConfig],
        http: reqwest::Client,
    ) -> Result<Self, MessagingConfigError> {
        let mut hooks = BTreeMap::new();
        for config in channels {
            let channel = ChannelName::new(config.channel.clone())
                .map_err(MessagingConfigError::ChannelName)?;
            let Entry::Vacant(slot) = hooks.entry(channel) else {
                return Err(MessagingConfigError::DuplicateChannel {
                    channel: config.channel.clone(),
                });
            };
            slot.insert(webhook_url(config)?);
        }
        Ok(Self { http, hooks })
    }

    pub fn channels(&self) -> impl Iterator<Item = &ChannelName> {
        self.hooks.keys()
    }
}

#[async_trait]
impl Notifier for TeamsWebhooks {
    async fn send(&self, notification: &Notification) -> Result<(), NotifyError> {
        let hook = match &notification.recipient {
            Recipient::Channel(channel) => self.hooks.get(channel).map(|url| (channel, url)),
            Recipient::Email(_) => None,
        };
        let Some((channel, url)) = hook else {
            return Err(NotifyError::UnsupportedRecipient(
                notification.recipient.clone(),
            ));
        };
        let response = self
            .http
            .post(url.as_str())
            .timeout(TEAMS_TIMEOUT)
            .json(&card(notification))
            .send()
            .await
            .map_err(|error| {
                NotifyError::Unavailable(format!(
                    "Teams could not be reached for channel {channel}: {}",
                    error.without_url()
                ))
            })?;
        answer(channel, response.status())
    }
}

fn webhook_url(config: &TeamsChannelConfig) -> Result<Url, MessagingConfigError> {
    let not_https = || MessagingConfigError::WebhookUrl {
        channel: config.channel.clone(),
    };
    let text = SecretString::from_file(&config.webhook_file).map_err(|source| {
        MessagingConfigError::WebhookFile {
            channel: config.channel.clone(),
            source,
        }
    })?;
    let url = Url::parse(text.expose().trim()).map_err(|_| not_https())?;
    let loopback = match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    };
    match url.scheme() {
        "https" => Ok(url),
        "http" if loopback => Ok(url),
        _ => Err(not_https()),
    }
}

fn answer(channel: &ChannelName, status: StatusCode) -> Result<(), NotifyError> {
    if status.is_success() {
        Ok(())
    } else if status.is_server_error()
        || status == StatusCode::TOO_MANY_REQUESTS
        || status == StatusCode::REQUEST_TIMEOUT
    {
        Err(NotifyError::Unavailable(format!(
            "Teams answered {status} for channel {channel}"
        )))
    } else {
        Err(NotifyError::Rejected(format!(
            "Teams refused the message for channel {channel} with {status}; check that the channel's webhook still exists"
        )))
    }
}

fn card(notification: &Notification) -> Value {
    json!({
        "type": "message",
        "attachments": [{
            "contentType": "application/vnd.microsoft.card.adaptive",
            "content": {
                "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                "type": "AdaptiveCard",
                "version": "1.4",
                "body": [
                    {
                        "type": "TextBlock",
                        "text": notification.subject,
                        "weight": "Bolder",
                        "size": "Medium",
                        "wrap": true
                    },
                    { "type": "TextBlock", "text": notification.body, "wrap": true }
                ]
            }
        }]
    })
}
