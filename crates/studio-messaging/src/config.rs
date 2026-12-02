use std::path::PathBuf;

use serde::Deserialize;
use studio_auth::secret::SecretFileError;
use studio_ports::value::InvalidValue;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessagingConfig {
    pub smtp: Option<SmtpConfig>,
    #[serde(default)]
    pub teams: Vec<TeamsChannelConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub security: SmtpSecurity,
    pub sender: String,
    pub credentials: Option<SmtpCredentials>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum SmtpSecurity {
    #[serde(rename = "starttls")]
    StartTls,
    #[serde(rename = "tls")]
    Tls,
    #[serde(rename = "none")]
    Plain,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmtpCredentials {
    pub username: String,
    pub password_file: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamsChannelConfig {
    pub channel: String,
    pub webhook_file: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum MessagingConfigError {
    #[error("notifications.smtp.host {host} cannot be used: {source}")]
    SmtpHost {
        host: String,
        source: lettre::transport::smtp::Error,
    },
    #[error(
        "notifications.smtp.sender {sender:?} is not a mailbox; write it as \"REVA AI Studio <ai-studio@example.org>\""
    )]
    Sender { sender: String },
    #[error("notifications.smtp.credentials.password_file: {0}")]
    SmtpPassword(SecretFileError),
    #[error("notifications.teams: {0}")]
    ChannelName(InvalidValue),
    #[error("notifications.teams lists channel {channel} twice; keep one entry")]
    DuplicateChannel { channel: String },
    #[error("notifications.teams webhook_file for channel {channel}: {source}")]
    WebhookFile {
        channel: String,
        source: SecretFileError,
    },
    #[error(
        "the webhook_file for Teams channel {channel} does not hold an https URL; paste the URL Teams showed when the webhook was created"
    )]
    WebhookUrl { channel: String },
}
