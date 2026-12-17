#![forbid(unsafe_code)]

mod domain;
mod error;
mod http;
mod inbox;
mod jobs;
mod reminders;
mod service;
mod store;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post, put};
use studio_plugin::events::teaching::{GradesReleased, LabPublished};
use studio_plugin::events::{NotificationRequested, NotificationWithFiles};
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, PluginState, Routes, Subscription};
use studio_ports::notifier::{ChannelName, Notifier};
use studio_ports::roster::Roster;
use studio_ports::submissions::Submissions;

pub const SET_PREFERENCES: Permission = Permission::new("notifications.set_preferences");
pub const CONFIGURE: Permission = Permission::new("notifications.configure");

pub const PERMISSIONS: &[Permission] = &[SET_PREFERENCES, CONFIGURE];

pub struct Notifications {
    notifier: Arc<dyn Notifier>,
    roster: Arc<dyn Roster>,
    submissions: Arc<dyn Submissions>,
    delivery: http::Delivery,
}

impl Notifications {
    pub fn new(
        notifier: Arc<dyn Notifier>,
        teams_channels: Vec<ChannelName>,
        roster: Arc<dyn Roster>,
        submissions: Arc<dyn Submissions>,
    ) -> Self {
        Self {
            notifier,
            roster,
            submissions,
            delivery: http::Delivery {
                teams_channels: teams_channels.into(),
                mail_ready: true,
            },
        }
    }

    #[must_use]
    pub fn mail_ready(mut self, ready: bool) -> Self {
        self.delivery.mail_ready = ready;
        self
    }
}

impl Plugin for Notifications {
    fn id(&self) -> &'static str {
        "notifications"
    }

    fn title(&self) -> &'static str {
        "Notifications"
    }

    fn summary(&self) -> &'static str {
        "Sends reminders, news and decisions by email and Teams, and keeps them in the app when mail cannot be sent."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn routes(&self) -> Routes {
        let delivery = Extension(self.delivery.clone());
        Routes::new()
            .route(
                "/preferences",
                SET_PREFERENCES,
                get(http::preferences)
                    .put(http::save_preferences)
                    .layer(delivery.clone()),
            )
            .route(
                "/test",
                SET_PREFERENCES,
                post(http::send_test).layer(delivery.clone()),
            )
            .route(
                "/inbox",
                SET_PREFERENCES,
                get(inbox::list).layer(delivery.clone()),
            )
            .route("/inbox/{id}/read", SET_PREFERENCES, post(inbox::mark_read))
            .route("/templates", CONFIGURE, get(http::templates))
            .route("/templates/{topic}", CONFIGURE, put(http::save_template))
            .route("/deliveries", CONFIGURE, get(http::deliveries))
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Account",
                label: "Notifications",
                path: "/settings/notifications",
                permission: SET_PREFERENCES,
            },
            NavEntry {
                section: "Account",
                label: "Messages",
                path: "/messages",
                permission: SET_PREFERENCES,
            },
            NavEntry {
                section: "Administration",
                label: "Notification templates",
                path: "/admin/notifications/templates",
                permission: CONFIGURE,
            },
            NavEntry {
                section: "Administration",
                label: "Notification log",
                path: "/admin/notifications/deliveries",
                permission: CONFIGURE,
            },
        ]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        vec![
            jobs::deliver(Arc::clone(&self.notifier)),
            jobs::remind(Arc::clone(&self.roster), Arc::clone(&self.submissions)),
        ]
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        vec![
            Subscription::new(
                "notifications.queue_delivery",
                |request: NotificationRequested, state: PluginState| async move {
                    service::request_delivery(&state, request).await
                },
            ),
            Subscription::new(
                "notifications.queue_delivery_with_files",
                |request: NotificationWithFiles, state: PluginState| async move {
                    service::request_delivery_with_files(&state, request).await
                },
            ),
            Subscription::new(
                "notifications.remind_of_lab",
                |published: LabPublished, state: PluginState| async move {
                    reminders::lab_published(&state, published).await
                },
            ),
            Subscription::new(
                "notifications.remind_of_grades",
                |released: GradesReleased, state: PluginState| async move {
                    reminders::grades_released(&state, released).await
                },
            ),
        ]
    }
}
