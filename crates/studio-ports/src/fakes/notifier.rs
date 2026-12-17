use std::sync::Mutex;

use async_trait::async_trait;

use super::{Faults, lock};
use crate::notifier::{Attachment, Notification, Notifier, NotifyError};

/// A notifier that keeps every delivered notification in memory.
///
/// ```
/// use studio_ports::fakes::CollectingNotifier;
///
/// let notifier = CollectingNotifier::new();
/// assert_eq!(notifier.sent().len(), 0);
/// ```
pub struct CollectingNotifier {
    sent: Mutex<Vec<Notification>>,
    attached: Mutex<Vec<(Notification, Vec<Attachment>)>>,
    faults: Faults<NotifyError>,
}

impl CollectingNotifier {
    /// A notifier that has sent nothing.
    #[must_use]
    pub fn new() -> Self {
        Self {
            sent: Mutex::new(Vec::new()),
            attached: Mutex::new(Vec::new()),
            faults: Faults::new(),
        }
    }

    /// Every notification delivered so far, oldest first.
    #[must_use]
    pub fn sent(&self) -> Vec<Notification> {
        lock(&self.sent).clone()
    }

    /// Every notification delivered with files, oldest first.
    #[must_use]
    pub fn sent_with_attachments(&self) -> Vec<(Notification, Vec<Attachment>)> {
        lock(&self.attached).clone()
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<NotifyError> {
        &self.faults
    }
}

impl Default for CollectingNotifier {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Notifier for CollectingNotifier {
    async fn send(&self, notification: &Notification) -> Result<(), NotifyError> {
        self.faults.admit().await?;
        lock(&self.sent).push(notification.clone());
        Ok(())
    }

    async fn send_with_attachments(
        &self,
        notification: &Notification,
        attachments: &[Attachment],
    ) -> Result<(), NotifyError> {
        self.send(notification).await?;
        lock(&self.attached).push((notification.clone(), attachments.to_vec()));
        Ok(())
    }
}
