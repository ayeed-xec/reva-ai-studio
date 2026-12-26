#![forbid(unsafe_code)]

mod admission;
pub mod bookings;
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
use axum::routing::{delete, get, post};
use studio_compute::provider::ComputeProvider;
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, Routes};
use studio_ports::datasets::DatasetLibrary;

use crate::bookings::BookedShares;
use crate::config::Settings;
use crate::service::Experiments;

pub const SUBMIT: Permission = Permission::new("queue.submit");
pub const APPROVE_WINDOW: Permission = Permission::new("queue.approve_window");

pub const PERMISSIONS: &[Permission] = &[SUBMIT, APPROVE_WINDOW];

pub struct Queue {
    desk: Arc<Experiments>,
}

impl Queue {
    pub fn new(
        settings: Settings,
        compute: Arc<dyn ComputeProvider>,
        bookings: Arc<dyn BookedShares>,
        library: Arc<dyn DatasetLibrary>,
    ) -> Self {
        Self {
            desk: Arc::new(Experiments {
                settings,
                compute,
                bookings,
                library,
            }),
        }
    }
}

impl Plugin for Queue {
    fn id(&self) -> &'static str {
        "queue"
    }

    fn title(&self) -> &'static str {
        "Training queue"
    }

    fn summary(&self) -> &'static str {
        "Researchers queue training experiments that run when GPUs are free."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn routes(&self) -> Routes {
        let desk = Extension(Arc::clone(&self.desk));
        Routes::new()
            .route("/board", SUBMIT, get(http::board).layer(desk.clone()))
            .route("/jobs", SUBMIT, post(http::submit).layer(desk.clone()))
            .route("/jobs/{id}", SUBMIT, delete(http::delete))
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
            .route(
                "/windows",
                SUBMIT,
                post(http::request_window).layer(desk.clone()),
            )
            .route("/waiting", APPROVE_WINDOW, get(http::waiting).layer(desk))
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
                label: "Waiting training jobs",
                path: "/admin/training-queue",
                permission: APPROVE_WINDOW,
            },
        ]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        vec![admission::handler(Arc::clone(&self.desk))]
    }
}
