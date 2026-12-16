use std::collections::BTreeMap;

use serde_json::{Map, Value};
use sqlx::PgExecutor;
use studio_db::DbError;
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::events::{NotificationRequested, NotificationWithFiles};
use studio_plugin::{Job, PluginState, UserId};
use studio_ports::identity::EmailAddress;
use studio_ports::notifier::{ChannelName, Notification, Notifier, NotifyError, Recipient};
use time::OffsetDateTime;

use crate::domain::{
    Channel, ChannelKind, DeliveryId, DeliveryState, Invalid, Preferences, QuietHours,
    TemplateText, Topic, utc_offset,
};
use crate::error::NotificationsError;
use crate::inbox;
use crate::jobs::Deliver;
use crate::store::Kept;
use crate::store::{self, DeliveryRow, NewDelivery, PreferencesRow, Settlement, TemplateRow};

const DELIVERY_LOG_LENGTH: i64 = 200;
pub(crate) const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
const TEST_TOPIC: &str = "notifications.test";

struct Destination {
    channel: ChannelKind,
    address: Option<String>,
    unreachable: Option<String>,
}

enum Attempt {
    Delivered {
        subject: String,
    },
    Failed {
        subject: Option<String>,
        body: Option<String>,
        retryable: bool,
        reason: String,
    },
}

pub(crate) async fn request_delivery(
    state: &PluginState,
    request: NotificationRequested,
) -> Result<(), NotificationsError> {
    queue(state, request, false, None).await
}

pub(crate) async fn request_delivery_with_files(
    state: &PluginState,
    request: NotificationWithFiles,
) -> Result<(), NotificationsError> {
    let size: usize = request.files.iter().map(|file| file.bytes.len()).sum();
    let files = (size <= MAX_ATTACHMENT_BYTES).then(|| inbox::encode_files(&request.files));
    if files.is_none() {
        tracing::warn!(
            size,
            "attachments over the size limit were left off a notification"
        );
    }
    queue(state, request.request, false, files).await
}

pub(crate) async fn send_test(
    state: &PluginState,
    user: UserId,
    mail_ready: bool,
) -> Result<ChannelKind, NotificationsError> {
    let preferences = preferences(state, user).await?;
    let channel = match &preferences.channel {
        Channel::Muted => return Err(NotificationsError::NothingToTest),
        Channel::Email if !mail_ready => return Err(NotificationsError::MailNotSetUp),
        Channel::Email => "email",
        Channel::Teams(_) => "Teams",
    };
    let request = NotificationRequested {
        recipient: user,
        topic: TEST_TOPIC,
        reference: DeliveryId::generate().to_string(),
        facts: BTreeMap::from([("channel", channel.to_owned())]),
    };
    queue(state, request, true, None).await?;
    Ok(preferences.channel.kind())
}

async fn queue(
    state: &PluginState,
    request: NotificationRequested,
    at_once: bool,
    files: Option<Value>,
) -> Result<(), NotificationsError> {
    let topic = Topic::new(request.topic)?;
    let recipient = request.recipient.as_uuid();
    let person = studio_auth::service::users(state.db.pool())
        .await?
        .into_iter()
        .find(|user| user.id.as_uuid() == recipient)
        .ok_or(NotificationsError::UnknownRecipient(recipient))?;
    let preferences = preferences(state, request.recipient).await?;
    let destination = match &preferences.channel {
        Channel::Muted => return Ok(()),
        Channel::Teams(channel) => Destination {
            channel: ChannelKind::Teams,
            address: Some(channel.to_string()),
            unreachable: None,
        },
        Channel::Email => Destination {
            channel: ChannelKind::Email,
            unreachable: person.email.is_none().then(|| {
                format!(
                    "{} has no email address on record. Add one to their account, or ask them to choose Teams in their notification settings.",
                    person.display_name
                )
            }),
            address: person.email,
        },
    };
    let now = state.clock.now();
    let deliver_after = if at_once {
        now
    } else {
        preferences.deliver_after(now)
    };
    let request_facts = request.facts.clone();
    let facts: Map<String, Value> = request
        .facts
        .into_iter()
        .map(|(name, value)| (name.to_owned(), Value::String(value)))
        .collect();
    let id = DeliveryId::generate();
    let mut transaction = state.db.pool().begin().await?;
    let inserted = store::insert_delivery(
        &mut *transaction,
        &NewDelivery {
            id,
            recipient,
            recipient_name: &person.display_name,
            topic: topic.as_str(),
            reference: &request.reference,
            facts: &Value::Object(facts),
            channel: destination.channel,
            address: destination.address.as_deref(),
            state: if destination.unreachable.is_some() {
                DeliveryState::Failed
            } else {
                DeliveryState::Queued
            },
            last_error: destination.unreachable.as_deref(),
            deliver_after,
            now,
        },
    )
    .await?;
    if inserted && let Some(files) = &files {
        store::attach(&mut *transaction, id, files).await?;
    }
    if inserted && destination.unreachable.is_none() {
        enqueue(&mut *transaction, id, deliver_after).await?;
    }
    if inserted && let Some(reason) = destination.unreachable.as_deref() {
        let (subject, body) =
            written(&mut *transaction, topic.as_str(), &facts_of(&request_facts)).await?;
        store::keep(
            &mut *transaction,
            &Kept {
                user: recipient,
                delivery: Some(id),
                topic: topic.as_str(),
                subject: &subject,
                body: &body,
                reason: Some(reason),
                now,
            },
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(())
}

async fn enqueue(
    executor: impl PgExecutor<'_>,
    delivery: DeliveryId,
    run_at: OffsetDateTime,
) -> Result<(), NotificationsError> {
    let payload = serde_json::to_value(Deliver { delivery })?;
    studio_db::store::enqueue_job(
        executor,
        &NewJob {
            id: JobId::generate(),
            kind: Deliver::KIND,
            idempotency_key: &delivery.to_string(),
            payload: &payload,
            max_attempts: Deliver::MAX_ATTEMPTS,
            run_at,
        },
    )
    .await?;
    Ok(())
}

pub(crate) async fn deliver(
    state: &PluginState,
    notifier: &dyn Notifier,
    id: DeliveryId,
) -> Result<(), NotificationsError> {
    let pool = state.db.pool();
    let Some(delivery) = store::delivery(pool, id).await? else {
        return Ok(());
    };
    if delivery.state.is_settled() {
        return Ok(());
    }
    let attempts = delivery.attempts.saturating_add(1);
    let attempt_number =
        u32::try_from(attempts).map_err(|_| DbError::OutOfRange { column: "attempts" })?;
    let outcome = attempt(pool, notifier, &delivery, id).await?;
    let now = state.clock.now();
    match outcome {
        Attempt::Delivered { subject } => {
            let settlement = Settlement {
                state: DeliveryState::Delivered,
                attempts,
                subject: Some(&subject),
                error: None,
                now,
            };
            store::settle_delivery(pool, id, &settlement).await?;
            store::clear_attachments(pool, id).await?;
            Ok(())
        }
        Attempt::Failed {
            subject,
            body,
            retryable,
            reason,
        } => {
            let next =
                DeliveryState::after_failure(attempt_number, Deliver::MAX_ATTEMPTS, retryable);
            if next == DeliveryState::Failed
                && let (Some(subject), Some(body), Some(user)) = (
                    subject.as_deref(),
                    body.as_deref(),
                    store::recipient_of(pool, id).await?,
                )
            {
                store::keep(
                    pool,
                    &Kept {
                        user,
                        delivery: Some(id),
                        topic: &delivery.topic,
                        subject,
                        body,
                        reason: Some(&reason),
                        now,
                    },
                )
                .await?;
            }
            let settlement = Settlement {
                state: next,
                attempts,
                subject: subject.as_deref(),
                error: Some(&reason),
                now,
            };
            store::settle_delivery(pool, id, &settlement).await?;
            if next != DeliveryState::Retrying {
                store::clear_attachments(pool, id).await?;
            }
            if next == DeliveryState::Retrying {
                Err(NotificationsError::Retrying(reason))
            } else {
                Ok(())
            }
        }
    }
}

async fn attempt(
    pool: &sqlx::PgPool,
    notifier: &dyn Notifier,
    delivery: &DeliveryRow,
    id: DeliveryId,
) -> Result<Attempt, NotificationsError> {
    let refused = |reason: String| Attempt::Failed {
        subject: None,
        body: None,
        retryable: false,
        reason,
    };
    let Some(template) = store::template(pool, &delivery.topic).await? else {
        return Ok(Attempt::Failed {
            subject: None,
            body: None,
            retryable: true,
            reason: format!(
                "There is no template for {} yet. Add one under Notification templates; delivery is retried until then.",
                delivery.topic
            ),
        });
    };
    let recipient = match recipient(delivery.channel, delivery.address.as_deref()) {
        Ok(recipient) => recipient,
        Err(reason) => return Ok(refused(reason)),
    };
    let rendered = match TemplateText::new(template.subject, template.body)
        .and_then(|text| text.render(&facts(&delivery.facts)))
    {
        Ok(rendered) => rendered,
        Err(invalid) => return Ok(refused(invalid.to_string())),
    };
    let notification = Notification {
        recipient,
        subject: rendered.subject,
        body: rendered.body,
    };
    let files = store::attachments(pool, id).await?;
    let sent = if files.is_empty() {
        notifier.send(&notification).await
    } else {
        notifier.send_with_attachments(&notification, &files).await
    };
    Ok(match sent {
        Ok(()) => Attempt::Delivered {
            subject: notification.subject,
        },
        Err(error) => Attempt::Failed {
            subject: Some(notification.subject),
            body: Some(notification.body),
            retryable: matches!(error, NotifyError::Unavailable(_)),
            reason: error.to_string(),
        },
    })
}

fn recipient(channel: ChannelKind, address: Option<&str>) -> Result<Recipient, String> {
    let address = address.unwrap_or_default();
    match channel {
        ChannelKind::Email => EmailAddress::new(address)
            .map(Recipient::Email)
            .map_err(|_| {
                format!("{address:?} is not an email address. Correct it on the person's account.")
            }),
        ChannelKind::Teams => ChannelName::new(address)
            .map(Recipient::Channel)
            .map_err(|_| format!("{address:?} is not a Teams channel name.")),
        ChannelKind::Muted => Err("The person had muted notifications.".to_owned()),
    }
}

fn facts_of(given: &BTreeMap<&'static str, String>) -> BTreeMap<String, String> {
    given
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect()
}

async fn written(
    executor: impl PgExecutor<'_>,
    topic: &str,
    facts: &BTreeMap<String, String>,
) -> Result<(String, String), NotificationsError> {
    let rendered = store::template(executor, topic)
        .await?
        .and_then(|template| {
            TemplateText::new(template.subject, template.body)
                .and_then(|text| text.render(facts))
                .ok()
        });
    Ok(match rendered {
        Some(rendered) => (rendered.subject, rendered.body),
        None => (
            topic.to_owned(),
            facts
                .iter()
                .map(|(name, value)| format!("{name}: {value}"))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    })
}

fn facts(stored: &Value) -> BTreeMap<String, String> {
    stored
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
        .collect()
}

pub(crate) async fn preferences(
    state: &PluginState,
    user: UserId,
) -> Result<Preferences, NotificationsError> {
    let stored = store::preferences(state.db.pool(), user.as_uuid()).await?;
    Ok(stored
        .map(preferences_from)
        .transpose()?
        .unwrap_or_default())
}

pub(crate) async fn save_preferences(
    state: &PluginState,
    user: UserId,
    preferences: Preferences,
    teams_channels: &[ChannelName],
) -> Result<Preferences, NotificationsError> {
    if let Some(channel) = preferences
        .channel
        .teams_channel()
        .filter(|channel| !teams_channels.contains(channel))
    {
        return Err(NotificationsError::UnknownTeamsChannel {
            channel: channel.to_string(),
            available: teams_channels.iter().map(ToString::to_string).collect(),
        });
    }
    let quiet = preferences.quiet_hours.map(QuietHours::minutes);
    let minutes = |minute: u16| i16::try_from(minute).map_err(|_| Invalid::QuietHoursTime);
    let row = PreferencesRow {
        channel: preferences.channel.kind(),
        teams_channel: preferences.channel.teams_channel().map(ToString::to_string),
        quiet_from: quiet.map(|(from, _)| minutes(from)).transpose()?,
        quiet_until: quiet.map(|(_, until)| minutes(until)).transpose()?,
        utc_offset_minutes: preferences.utc_offset.whole_minutes(),
    };
    store::save_preferences(state.db.pool(), user.as_uuid(), &row, state.clock.now()).await?;
    Ok(preferences)
}

fn preferences_from(row: PreferencesRow) -> Result<Preferences, Invalid> {
    let minutes = |minute: i16| u16::try_from(minute).map_err(|_| Invalid::QuietHoursTime);
    let quiet_hours = match (row.quiet_from, row.quiet_until) {
        (Some(from), Some(until)) => {
            Some(QuietHours::from_minutes(minutes(from)?, minutes(until)?)?)
        }
        _ => None,
    };
    Ok(Preferences {
        channel: Channel::new(row.channel, row.teams_channel)?,
        quiet_hours,
        utc_offset: utc_offset(row.utc_offset_minutes)?,
    })
}

pub(crate) async fn templates(state: &PluginState) -> Result<Vec<TemplateRow>, NotificationsError> {
    Ok(store::templates(state.db.pool()).await?)
}

pub(crate) async fn save_template(
    state: &PluginState,
    topic: &str,
    subject: String,
    body: String,
) -> Result<TemplateRow, NotificationsError> {
    let topic = Topic::new(topic)?;
    let text = TemplateText::new(subject, body)?;
    Ok(store::save_template(
        state.db.pool(),
        topic.as_str(),
        &text.subject,
        &text.body,
        state.clock.now(),
    )
    .await?)
}

pub(crate) async fn recent_deliveries(
    state: &PluginState,
) -> Result<Vec<DeliveryRow>, NotificationsError> {
    Ok(store::recent_deliveries(state.db.pool(), DELIVERY_LOG_LENGTH).await?)
}
