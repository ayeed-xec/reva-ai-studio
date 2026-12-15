#![forbid(unsafe_code)]

pub mod capacity;
pub mod contract;
pub mod error;
mod http;
pub mod plan;
pub mod service;
pub mod settings;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};
use studio_ports::notifier::Notifier;

pub const VIEW: Permission = Permission::new("planner.view");
pub const BOOK: Permission = Permission::new("planner.book");
pub const REQUEST: Permission = Permission::new("planner.request");
pub const MANAGE: Permission = Permission::new("planner.manage");

#[derive(Default)]
pub struct Planner {
    courier: Option<Arc<dyn Notifier>>,
}

impl Planner {
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn notifying(mut self, courier: Arc<dyn Notifier>) -> Self {
        self.courier = Some(courier);
        self
    }
}

impl Plugin for Planner {
    fn id(&self) -> &'static str {
        "planner"
    }

    fn title(&self) -> &'static str {
        "Calendar and planner"
    }

    fn summary(&self) -> &'static str {
        "One GPU calendar for labs, practice, personal use and blocked time."
    }

    fn permissions(&self) -> &'static [Permission] {
        &[VIEW, BOOK, REQUEST, MANAGE]
    }

    fn routes(&self) -> Routes {
        let courier: http::Courier = self.courier.clone();
        Routes::new()
            .route("/preview", BOOK, post(http::preview))
            .route("/labs", BOOK, post(http::labs))
            .route("/requests", REQUEST, post(http::requests))
            .route("/blocks", MANAGE, post(http::blocks))
            .route("/calendar", VIEW, get(http::calendar))
            .route("/reservations/{id}/turns", VIEW, get(http::turns))
            .route("/reservations/{id}/decide", MANAGE, post(http::decide))
            .route(
                "/reservations/{id}/cancel",
                VIEW,
                post(http::cancel).layer(Extension(courier)),
            )
            .route(
                "/settings",
                MANAGE,
                get(http::get_settings).put(http::put_settings),
            )
            .route(
                "/approval-rules",
                MANAGE,
                get(http::get_rules).put(http::put_rules),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Teaching",
                label: "Timetable and booking",
                path: "/planner/booking",
                permission: BOOK,
            },
            NavEntry {
                section: "Administration",
                label: "GPU calendar",
                path: "/planner/calendar",
                permission: MANAGE,
            },
            NavEntry {
                section: "Learn",
                label: "Practice requests",
                path: "/planner/practice",
                permission: REQUEST,
            },
        ]
    }
}
