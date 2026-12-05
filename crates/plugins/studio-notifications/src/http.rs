use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState};
use studio_ports::notifier::ChannelName;
use time::OffsetDateTime;

use crate::domain::{
    Channel, ChannelKind, DeliveryId, DeliveryState, Preferences, QuietHours, utc_offset,
};
use crate::error::NotificationsError;
use crate::service;
use crate::store::{DeliveryRow, TemplateRow};

#[derive(Clone)]
pub(crate) struct Delivery {
    pub(crate) teams_channels: Arc<[ChannelName]>,
    pub(crate) mail_ready: bool,
}

#[derive(Serialize)]
pub(crate) struct TestSent {
    channel: ChannelKind,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct QuietHoursView {
    from_minute: u16,
    until_minute: u16,
}

#[derive(Serialize)]
pub(crate) struct PreferencesView {
    channel: ChannelKind,
    teams_channel: Option<String>,
    quiet_hours: Option<QuietHoursView>,
    utc_offset_minutes: i16,
    teams_channels: Vec<String>,
    email_ready: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreferencesForm {
    channel: ChannelKind,
    teams_channel: Option<String>,
    quiet_hours: Option<QuietHoursView>,
    utc_offset_minutes: i16,
}

#[derive(Serialize)]
pub(crate) struct TemplateList {
    templates: Vec<TemplateView>,
}

#[derive(Serialize)]
pub(crate) struct TemplateView {
    topic: String,
    subject: String,
    body: String,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TemplateForm {
    subject: String,
    body: String,
}

#[derive(Serialize)]
pub(crate) struct DeliveryLog {
    deliveries: Vec<DeliveryView>,
}

#[derive(Serialize)]
pub(crate) struct DeliveryView {
    id: DeliveryId,
    recipient_name: String,
    topic: String,
    channel: ChannelKind,
    address: Option<String>,
    state: DeliveryState,
    attempts: i32,
    last_error: Option<String>,
    subject: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    deliver_after: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    delivered_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

pub(crate) async fn preferences(
    State(state): State<PluginState>,
    Extension(delivery): Extension<Delivery>,
    caller: Caller,
) -> Result<Json<PreferencesView>, NotificationsError> {
    let preferences = service::preferences(&state, caller.user()).await?;
    Ok(Json(view(&preferences, &delivery)))
}

pub(crate) async fn send_test(
    State(state): State<PluginState>,
    Extension(delivery): Extension<Delivery>,
    caller: Caller,
) -> Result<Json<TestSent>, NotificationsError> {
    let channel = service::send_test(&state, caller.user(), delivery.mail_ready).await?;
    Ok(Json(TestSent { channel }))
}

pub(crate) async fn save_preferences(
    State(state): State<PluginState>,
    Extension(delivery): Extension<Delivery>,
    caller: Caller,
    Json(form): Json<PreferencesForm>,
) -> Result<Json<PreferencesView>, NotificationsError> {
    let quiet_hours = form
        .quiet_hours
        .map(|quiet| QuietHours::from_minutes(quiet.from_minute, quiet.until_minute))
        .transpose()?;
    let preferences = Preferences {
        channel: Channel::new(form.channel, form.teams_channel)?,
        quiet_hours,
        utc_offset: utc_offset(form.utc_offset_minutes)?,
    };
    let saved =
        service::save_preferences(&state, caller.user(), preferences, &delivery.teams_channels)
            .await?;
    Ok(Json(view(&saved, &delivery)))
}

fn view(preferences: &Preferences, delivery: &Delivery) -> PreferencesView {
    PreferencesView {
        channel: preferences.channel.kind(),
        teams_channel: preferences.channel.teams_channel().map(ToString::to_string),
        quiet_hours: preferences.quiet_hours.map(|quiet| {
            let (from_minute, until_minute) = quiet.minutes();
            QuietHoursView {
                from_minute,
                until_minute,
            }
        }),
        utc_offset_minutes: preferences.utc_offset.whole_minutes(),
        teams_channels: delivery
            .teams_channels
            .iter()
            .map(ToString::to_string)
            .collect(),
        email_ready: delivery.mail_ready,
    }
}

pub(crate) async fn templates(
    State(state): State<PluginState>,
) -> Result<Json<TemplateList>, NotificationsError> {
    let templates = service::templates(&state).await?;
    Ok(Json(TemplateList {
        templates: templates.into_iter().map(TemplateView::from).collect(),
    }))
}

pub(crate) async fn save_template(
    State(state): State<PluginState>,
    Path(topic): Path<String>,
    Json(form): Json<TemplateForm>,
) -> Result<Json<TemplateView>, NotificationsError> {
    let saved = service::save_template(&state, &topic, form.subject, form.body).await?;
    Ok(Json(TemplateView::from(saved)))
}

pub(crate) async fn deliveries(
    State(state): State<PluginState>,
) -> Result<Json<DeliveryLog>, NotificationsError> {
    let deliveries = service::recent_deliveries(&state).await?;
    Ok(Json(DeliveryLog {
        deliveries: deliveries.into_iter().map(DeliveryView::from).collect(),
    }))
}

impl From<TemplateRow> for TemplateView {
    fn from(row: TemplateRow) -> Self {
        Self {
            topic: row.topic,
            subject: row.subject,
            body: row.body,
            updated_at: row.updated_at,
        }
    }
}

impl From<DeliveryRow> for DeliveryView {
    fn from(row: DeliveryRow) -> Self {
        Self {
            id: row.id,
            recipient_name: row.recipient_name,
            topic: row.topic,
            channel: row.channel,
            address: row.address,
            state: row.state,
            attempts: row.attempts,
            last_error: row.last_error,
            subject: row.subject,
            deliver_after: row.deliver_after,
            delivered_at: row.delivered_at,
            created_at: row.created_at,
        }
    }
}
