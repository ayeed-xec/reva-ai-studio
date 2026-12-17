#![forbid(unsafe_code)]

mod aidaptiv;
pub mod booking;
mod class;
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
use studio_compute::finetune::FinetuneSpace;
use studio_compute::provider::ComputeProvider;
use studio_plugin::{
    JobHandler, NavEntry, Permission, Plugin, PluginState, PolicyField, Routes, WorkCheck,
};
use studio_ports::datasets::DatasetLibrary;
use studio_ports::metrics::MetricsSource;
use studio_ports::roster::Roster;

use crate::booking::Bookings;
use crate::class::{admission, http as class_http};
use crate::config::Settings;
use crate::service::Trainer;

pub const RUN: Permission = Permission::new("finetune.run");
pub const RUN_RESEARCH: Permission = Permission::new("finetune.run_research");
pub const OPEN_LAB_WINDOW: Permission = Permission::new("finetune.open_lab_window");
pub const INSPECT_JOBS: Permission = Permission::new("finetune.inspect_jobs");

pub const PERMISSIONS: &[Permission] = &[RUN, RUN_RESEARCH, OPEN_LAB_WINDOW, INSPECT_JOBS];

pub const CLASS_BATCHES: PolicyField = PolicyField::batches(
    "finetune.class_batches",
    "Batches that may use class fine-tuning",
    "Students in other batches see fine-tuning but cannot start a class run. Runs already started carry on.",
);

pub struct Finetune {
    trainer: Arc<Trainer>,
}

impl Finetune {
    pub fn new(
        settings: Settings,
        compute: Arc<dyn ComputeProvider>,
        bookings: Arc<dyn Bookings>,
        metrics: Arc<dyn MetricsSource>,
        roster: Arc<dyn Roster>,
        library: Arc<dyn DatasetLibrary>,
        space: Option<Arc<dyn FinetuneSpace>>,
    ) -> Self {
        Self {
            trainer: Arc::new(Trainer {
                settings,
                compute,
                bookings,
                metrics,
                roster,
                library,
                space,
            }),
        }
    }
}

impl Plugin for Finetune {
    fn id(&self) -> &'static str {
        "finetune"
    }

    fn title(&self) -> &'static str {
        "Fine-tuning"
    }

    fn summary(&self) -> &'static str {
        "Students and researchers fine-tune models on their own datasets."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn scoped_permissions(&self) -> &'static [Permission] {
        &[OPEN_LAB_WINDOW]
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
            .route(
                "/runs/{id}/stop",
                RUN,
                post(http::stop).layer(trainer.clone()),
            )
            .route(
                "/aidaptiv/dry-run",
                INSPECT_JOBS,
                post(http::dry_run).layer(trainer.clone()),
            )
            .route(
                "/class-runs",
                RUN,
                post(class_http::submit).layer(trainer.clone()),
            )
            .route(
                "/datasets",
                RUN,
                get(class_http::datasets)
                    .post(class_http::upload)
                    .layer(trainer.clone()),
            )
            .route(
                "/lab-windows",
                OPEN_LAB_WINDOW,
                get(class_http::lab_windows)
                    .post(class_http::open_lab_window)
                    .layer(trainer.clone()),
            )
            .route(
                "/lab-windows/{id}/close",
                OPEN_LAB_WINDOW,
                post(class_http::close_lab_window).layer(trainer),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[NavEntry {
            section: "Compute",
            label: "Fine-tune",
            path: "/finetune",
            permission: RUN,
        }]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        vec![admission::handler(Arc::clone(&self.trainer))]
    }

    fn policies(&self) -> &'static [PolicyField] {
        &[CLASS_BATCHES]
    }

    fn running_work(&self, state: PluginState) -> WorkCheck {
        Box::pin(async move {
            class::service::class_work(&state)
                .await
                .map_err(|error| error.to_string())
        })
    }
}
