#![forbid(unsafe_code)]

pub mod config;
mod domain;
mod error;
mod http;
mod service;
mod spec;
mod store;
mod view;
mod windows;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post};
use studio_compute::provider::ComputeProvider;
use studio_plugin::{NavEntry, Permission, Plugin, Routes};

use crate::config::Settings;
use crate::service::Experiments;

pub const SUBMIT: Permission = Permission::new("queue.submit");
pub const APPROVE_WINDOW: Permission = Permission::new("queue.approve_window");

pub struct Queue {
    desk: Arc<Experiments>,
}

impl Queue {
    pub fn new(settings: Settings, compute: Arc<dyn ComputeProvider>) -> Self {
        Self {
            desk: Arc::new(Experiments { settings, compute }),
        }
    }
}

impl Plugin for Queue {
    fn id(&self) -> &'static str {
        "queue"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[SUBMIT, APPROVE_WINDOW]
    }

    fn routes(&self) -> Routes {
        let desk = Extension(Arc::clone(&self.desk));
        Routes::new()
            .route("/board", SUBMIT, get(http::board).layer(desk.clone()))
            .route("/jobs", SUBMIT, post(http::submit).layer(desk.clone()))
            .route(
                "/jobs/{id}/stop",
                SUBMIT,
                post(http::stop).layer(desk.clone()),
            )
            .route(
                "/jobs/{id}/resume",
                SUBMIT,
                post(http::resume).layer(desk.clone()),
            )
            .route("/windows", SUBMIT, post(http::request_window).layer(desk))
            .route(
                "/window-requests",
                APPROVE_WINDOW,
                get(http::window_requests),
            )
            .route(
                "/window-requests/{id}/approve",
                APPROVE_WINDOW,
                post(http::approve),
            )
            .route(
                "/window-requests/{id}/decline",
                APPROVE_WINDOW,
                post(http::decline),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Compute",
                label: "My experiments",
                path: "/experiments",
                permission: SUBMIT,
            },
            NavEntry {
                section: "Administration",
                label: "Whole-GPU requests",
                path: "/admin/whole-gpu",
                permission: APPROVE_WINDOW,
            },
        ]
    }
}
