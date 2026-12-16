//! Messages to people by email and to Teams channels.

use async_trait::async_trait;
use thiserror::Error;

use crate::identity::EmailAddress;
use crate::value::{InvalidValue, text_value};

/// Delivers one notification. Delivery is retried by the caller's job, so an
/// adapter reports failure rather than retrying itself.
///
/// ```
/// use studio_ports::fakes::CollectingNotifier;
/// use studio_ports::identity::EmailAddress;
/// use studio_ports::notifier::{Notification, Notifier, Recipient};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let notifier = CollectingNotifier::new();
/// let notification = Notification {
///     recipient: Recipient::Email(EmailAddress::new("asha.rao@example.org")?),
///     subject: "Booking confirmed".to_owned(),
///     body: "S3, Thursday 14:00 to 16:00".to_owned(),
/// };
/// notifier.send(&notification).await?;
/// assert_eq!(notifier.sent(), vec![notification]);
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait Notifier: Send + Sync {
    /// Delivers `notification` to its recipient.
    async fn send(&self, notification: &Notification) -> Result<(), NotifyError>;

    /// Sends the notification with files attached; channels that cannot carry files send it
    /// without them.
    async fn send_with_attachments(
        &self,
        notification: &Notification,
        attachments: &[Attachment],
    ) -> Result<(), NotifyError> {
        let _ = attachments;
        self.send(notification).await
    }
}

/// A file sent with a notification, such as a weekly report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// The name the file is saved under, such as `weekly-report.xlsx`.
    pub file_name: String,
    /// The file's media type, such as `application/pdf`.
    pub content_type: String,
    /// The file's contents.
    pub bytes: Vec<u8>,
}

/// One message to one recipient.
///
/// ```
/// use studio_ports::notifier::{ChannelName, Notification, Recipient};
///
/// let notification = Notification {
///     recipient: Recipient::Channel(ChannelName::new("gpu-operations")?),
///     subject: "Drift on worker-1".to_owned(),
///     body: "A pod runs on R2 without a booking.".to_owned(),
/// };
/// assert!(matches!(notification.recipient, Recipient::Channel(_)));
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// Who receives it.
    pub recipient: Recipient,
    /// The email subject or card title.
    pub subject: String,
    /// The plain-text body.
    pub body: String,
}

/// Where a notification goes.
///
/// ```
/// use studio_ports::identity::EmailAddress;
/// use studio_ports::notifier::Recipient;
///
/// let to = Recipient::Email(EmailAddress::new("lab-notices@example.org")?);
/// assert_eq!(to.to_string(), "lab-notices@example.org");
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Recipient {
    /// A person's mailbox.
    Email(EmailAddress),
    /// A Teams channel whose incoming webhook is configured under this name.
    Channel(ChannelName),
}

impl std::fmt::Display for Recipient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Email(address) => write!(formatter, "{address}"),
            Self::Channel(channel) => write!(formatter, "channel {channel}"),
        }
    }
}

/// The configured name of a Teams channel.
///
/// ```
/// use studio_ports::notifier::ChannelName;
///
/// assert!(ChannelName::new("gpu-operations").is_ok());
/// assert!(ChannelName::new("GPU Operations").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChannelName(String);

impl ChannelName {
    /// Accepts a DNS-label style name, as used for keys in `studio.toml`.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] when `value` is not lowercase letters, digits
    /// and inner hyphens.
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        crate::value::require_dns_label("channel name", &value)?;
        Ok(Self(value))
    }
}

text_value!(ChannelName);

/// Why a notification was not delivered.
///
/// ```
/// use studio_ports::notifier::NotifyError;
///
/// let error = NotifyError::Unavailable("mail server timed out".to_owned());
/// assert!(error.to_string().contains("retried"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NotifyError {
    /// The mail server or webhook could not be reached.
    #[error("the message could not be delivered ({0}); it will be retried")]
    Unavailable(String),
    /// This notifier has no route to the recipient.
    #[error("no delivery route is configured for {0}; add it to the notifications settings")]
    UnsupportedRecipient(Recipient),
    /// The mail server or webhook refused the message.
    #[error("the message was refused ({0}); check the recipient address")]
    Rejected(String),
}
