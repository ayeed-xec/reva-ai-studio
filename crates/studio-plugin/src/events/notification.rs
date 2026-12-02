use std::collections::BTreeMap;

use crate::{Event, UserId};

/// A plugin asks for a person to be told about something.
///
/// The notifications plugin renders the template named by `topic` with `facts`, honours the
/// person's channel and quiet hours, and delivers it as a background job. Publishing never
/// waits for delivery, so a mail server that is down cannot hold up the action that caused it.
/// A second request with the same recipient, topic and reference is ignored.
///
/// ```
/// use std::collections::BTreeMap;
///
/// use studio_plugin::UserId;
/// use studio_plugin::events::NotificationRequested;
/// use uuid::Uuid;
///
/// let request = NotificationRequested {
///     recipient: UserId::from_uuid(Uuid::nil()),
///     topic: "grading.released",
///     reference: "submission-81".to_owned(),
///     facts: BTreeMap::from([("lab", "Intro to NumPy".to_owned()), ("score", "18 of 20".to_owned())]),
/// };
///
/// assert_eq!(request.facts["score"], "18 of 20");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationRequested {
    /// Who is told.
    pub recipient: UserId,
    /// The template to use, `<plugin id>.<what happened>`, such as `grading.released`.
    pub topic: &'static str,
    /// What the notification is about, unique for the recipient and topic, such as a booking id.
    pub reference: String,
    /// The values the template's `{{name}}` placeholders are replaced with.
    pub facts: BTreeMap<&'static str, String>,
}

impl Event for NotificationRequested {
    const NAME: &'static str = "notifications.requested";
}
