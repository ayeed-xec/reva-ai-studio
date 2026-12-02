#![forbid(unsafe_code)]

pub mod booking;
pub mod config;
mod domain;
mod error;
mod http;
mod job;
mod run;
mod service;
mod store;
pub mod template;
mod view;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post};
use studio_compute::provider::ComputeProvider;
use studio_plugin::{NavEntry, Permission, Plugin, Routes};
use studio_ports::metrics::MetricsSource;

use crate::booking::Bookings;
use crate::config::Settings;
use crate::service::Trainer;

pub const RUN: Permission = Permission::new("finetune.run");
pub const RUN_RESEARCH: Permission = Permission::new("finetune.run_research");

pub struct Finetune {
    trainer: Arc<Trainer>,
}

impl Finetune {
    pub fn new(
        settings: Settings,
        compute: Arc<dyn ComputeProvider>,
        bookings: Arc<dyn Bookings>,
        metrics: Arc<dyn MetricsSource>,
    ) -> Self {
        Self {
            trainer: Arc::new(Trainer {
                settings,
                compute,
                bookings,
                metrics,
            }),
        }
    }
}

impl Plugin for Finetune {
    fn id(&self) -> &'static str {
        "finetune"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[RUN, RUN_RESEARCH]
    }

    fn routes(&self) -> Routes {
        let trainer = Extension(Arc::clone(&self.trainer));
        Routes::new()
            .route(
                "/run-options",
                RUN,
                get(http::options).layer(trainer.clone()),
            )
            .route(
                "/runs",
                RUN,
                get(http::list).post(http::start).layer(trainer.clone()),
            )
            .route("/runs/{id}", RUN, get(http::detail).layer(trainer.clone()))
            .route("/runs/{id}/stop", RUN, post(http::stop).layer(trainer))
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[NavEntry {
            section: "Compute",
            label: "Fine-tune",
            path: "/finetune",
            permission: RUN,
        }]
    }
}
