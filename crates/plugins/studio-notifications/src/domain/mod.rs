mod preferences;
mod template;

use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub(crate) use self::preferences::{Channel, ChannelKind, Preferences, QuietHours, utc_offset};
pub(crate) use self::template::{TemplateText, Topic};

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Invalid {
    #[error(
        "{0:?} is not a topic. A topic is a plugin id and an event joined by a dot, such as grading.released."
    )]
    Topic(String),
    #[error("The subject must be one line of 1 to 200 characters.")]
    Subject,
    #[error("The body must be 1 to 4000 characters.")]
    Body,
    #[error("A placeholder is not closed. Write placeholders as {{{{name}}}}.")]
    UnclosedPlaceholder,
    #[error(
        "{{{{{0}}}}} is not a placeholder name. Use lowercase letters, digits and underscores."
    )]
    PlaceholderName(String),
    #[error(
        "The template uses {{{{{0}}}}}, but the request gave no value for it. Remove the placeholder from the template or ask the plugin that sends it to include it."
    )]
    MissingFact(String),
    #[error("Quiet hours must be times between 00:00 and 23:59.")]
    QuietHoursTime,
    #[error("Quiet hours must start and end at different times.")]
    QuietHoursEmpty,
    #[error("The time zone offset must be between UTC-12:00 and UTC+14:00.")]
    UtcOffset,
    #[error("Choose the Teams channel to post to.")]
    TeamsChannelMissing,
    #[error("{0:?} is not a Teams channel name.")]
    TeamsChannelName(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub(crate) struct DeliveryId(Uuid);

impl DeliveryId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    pub(crate) fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl std::fmt::Display for DeliveryId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "notifications_delivery_state", rename_all = "snake_case")]
pub(crate) enum DeliveryState {
    Queued,
    Retrying,
    Delivered,
    Failed,
}

impl DeliveryState {
    pub(crate) fn is_settled(self) -> bool {
        matches!(self, Self::Delivered | Self::Failed)
    }

    pub(crate) fn after_failure(attempt: u32, max_attempts: NonZeroU32, retryable: bool) -> Self {
        if retryable && attempt < max_attempts.get() {
            Self::Retrying
        } else {
            Self::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::DeliveryState;

    const THREE: NonZeroU32 = NonZeroU32::MIN.saturating_add(2);

    #[test]
    fn a_retryable_failure_is_retried_until_the_last_attempt() {
        assert_eq!(
            DeliveryState::after_failure(1, THREE, true),
            DeliveryState::Retrying
        );
        assert_eq!(
            DeliveryState::after_failure(2, THREE, true),
            DeliveryState::Retrying
        );
        assert_eq!(
            DeliveryState::after_failure(3, THREE, true),
            DeliveryState::Failed
        );
    }

    #[test]
    fn a_refused_message_fails_at_once() {
        assert_eq!(
            DeliveryState::after_failure(1, THREE, false),
            DeliveryState::Failed
        );
    }

    #[test]
    fn only_delivered_and_failed_are_settled() {
        assert!(DeliveryState::Delivered.is_settled());
        assert!(DeliveryState::Failed.is_settled());
        assert!(!DeliveryState::Queued.is_settled());
        assert!(!DeliveryState::Retrying.is_settled());
    }
}
