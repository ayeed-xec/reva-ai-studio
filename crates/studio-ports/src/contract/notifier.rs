//! The contract of [`Notifier`].

use super::{Checked, ContractViolation, expect_failure};
use crate::notifier::{Notification, Notifier, NotifyError, Recipient};

/// Where the notifier suite sends its messages.
///
/// ```
/// use studio_ports::contract::notifier::NotifierFixture;
/// use studio_ports::identity::EmailAddress;
/// use studio_ports::notifier::{ChannelName, Recipient};
///
/// let fixture = NotifierFixture {
///     deliverable: Recipient::Email(EmailAddress::new("lab-notices@example.org")?),
///     undeliverable: Some(Recipient::Channel(ChannelName::new("gpu-operations")?)),
/// };
/// # drop(fixture);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone)]
pub struct NotifierFixture {
    /// A recipient the notifier delivers to.
    pub deliverable: Recipient,
    /// A recipient the notifier has no route to, when it has such a kind.
    pub undeliverable: Option<Recipient>,
}

/// Runs every notifier check against `notifier`.
///
/// ```
/// use studio_ports::contract::notifier::{run, NotifierFixture};
/// use studio_ports::fakes::CollectingNotifier;
/// use studio_ports::identity::EmailAddress;
/// use studio_ports::notifier::Recipient;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let fixture = NotifierFixture {
///     deliverable: Recipient::Email(EmailAddress::new("lab-notices@example.org")?),
///     undeliverable: None,
/// };
/// run(&CollectingNotifier::new(), &fixture).await?;
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns the first check the notifier fails.
pub async fn run(
    notifier: &dyn Notifier,
    fixture: &NotifierFixture,
) -> Result<(), ContractViolation> {
    deliverable_notification_is_accepted(notifier, fixture).await?;
    recipient_without_route_is_refused(notifier, fixture).await
}

async fn deliverable_notification_is_accepted(
    notifier: &dyn Notifier,
    fixture: &NotifierFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "deliverable_notification_is_accepted";
    notifier
        .send(&notification(fixture.deliverable.clone()))
        .await
        .during(CHECK)
}

async fn recipient_without_route_is_refused(
    notifier: &dyn Notifier,
    fixture: &NotifierFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "recipient_without_route_is_refused";
    let Some(recipient) = &fixture.undeliverable else {
        return Ok(());
    };
    expect_failure(
        CHECK,
        notifier.send(&notification(recipient.clone())).await,
        "UnsupportedRecipient",
        |error| matches!(error, NotifyError::UnsupportedRecipient(refused) if refused == recipient),
    )
}

fn notification(recipient: Recipient) -> Notification {
    Notification {
        recipient,
        subject: "REVA AI Studio delivery check".to_owned(),
        body: "This message checks that notifications reach this recipient.".to_owned(),
    }
}
