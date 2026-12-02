#![forbid(unsafe_code)]

mod domain;
mod error;
mod http;
mod jobs;
mod service;
mod store;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, put};
use studio_plugin::events::NotificationRequested;
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, PluginState, Routes, Subscription};
use studio_ports::notifier::{ChannelName, Notifier};

pub const SET_PREFERENCES: Permission = Permission::new("notifications.set_preferences");
pub const CONFIGURE: Permission = Permission::new("notifications.configure");

pub struct Notifications {
    notifier: Arc<dyn Notifier>,
    teams_channels: http::TeamsChannels,
}

impl Notifications {
    pub fn new(notifier: Arc<dyn Notifier>, teams_channels: Vec<ChannelName>) -> Self {
        Self {
            notifier,
            teams_channels: teams_channels.into(),
        }
    }
}

impl Plugin for Notifications {
    fn id(&self) -> &'static str {
        "notifications"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[SET_PREFERENCES, CONFIGURE]
    }

    fn routes(&self) -> Routes {
        let channels = Extension(Arc::clone(&self.teams_channels));
        Routes::new()
            .route(
                "/preferences",
                SET_PREFERENCES,
                get(http::preferences)
                    .put(http::save_preferences)
                    .layer(channels),
            )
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
        vec![jobs::deliver(Arc::clone(&self.notifier))]
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        vec![Subscription::new(
            "notifications.queue_delivery",
            |request: NotificationRequested, state: PluginState| async move {
                service::request_delivery(&state, request).await
            },
        )]
    }
}
