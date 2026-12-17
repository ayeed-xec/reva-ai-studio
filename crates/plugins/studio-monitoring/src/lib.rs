#![forbid(unsafe_code)]

mod cluster_alerts;
mod domain;
mod fleet;
mod history;
mod http;
mod jobs;
mod occupant;
mod overview;
mod service;
mod store;
mod usage;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post};
use studio_compute::names::Namespace;
use studio_compute::provider::ComputeProvider;
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, Routes};
use studio_ports::gpu::GpuDevice;
use studio_ports::inference::InferenceBackend;
use studio_ports::metrics::MetricsSource;

use crate::fleet::Fleet;

pub use crate::cluster_alerts::{ClusterAlert, ClusterAlerts};

pub const VIEW: Permission = Permission::new("monitoring.view");
pub const ACKNOWLEDGE: Permission = Permission::new("monitoring.acknowledge");
pub const VIEW_USAGE: Permission = Permission::new("monitoring.view_usage");

pub const PERMISSIONS: &[Permission] = &[VIEW, ACKNOWLEDGE, VIEW_USAGE];

pub struct Monitoring {
    fleet: Fleet,
}

impl Monitoring {
    pub fn new(
        metrics: Arc<dyn MetricsSource>,
        inference: Arc<dyn InferenceBackend>,
        devices: Vec<GpuDevice>,
    ) -> Self {
        Self {
            fleet: Fleet::new(metrics, inference, devices),
        }
    }

    #[must_use]
    pub fn naming_shares(self, shares: Vec<(GpuDevice, String)>) -> Self {
        Self {
            fleet: self.fleet.with_shares(shares),
        }
    }

    #[must_use]
    pub fn hearing_cluster_alerts(self, alerts: Arc<dyn ClusterAlerts>) -> Self {
        Self {
            fleet: self.fleet.with_alerts(alerts),
        }
    }

    #[must_use]
    pub fn placing_workloads(
        self,
        compute: Arc<dyn ComputeProvider>,
        namespaces: Vec<Namespace>,
    ) -> Self {
        Self {
            fleet: self.fleet.with_cluster(compute, namespaces),
        }
    }
}

impl Plugin for Monitoring {
    fn id(&self) -> &'static str {
        "monitoring"
    }

    fn title(&self) -> &'static str {
        "GPU monitoring"
    }

    fn summary(&self) -> &'static str {
        "Shows GPU memory, who holds each GPU, node memory and CPU, and raises alerts."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn routes(&self) -> Routes {
        let fleet = Extension(self.fleet.clone());
        Routes::new()
            .route("/overview", VIEW, get(http::overview).layer(fleet.clone()))
            .route("/gpus", VIEW, get(http::gpus).layer(fleet.clone()))
            .route("/history", VIEW, get(http::history).layer(fleet.clone()))
            .route(
                "/workloads",
                VIEW,
                get(http::workloads).layer(fleet.clone()),
            )
            .route("/serving", VIEW, get(http::serving).layer(fleet.clone()))
            .route("/usage", VIEW_USAGE, get(usage::show))
            .route("/usage/export", VIEW_USAGE, get(usage::export))
            .route(
                "/usage/unattributed",
                VIEW_USAGE,
                get(usage::unattributed).layer(fleet.clone()),
            )
            .route("/alerts", VIEW, get(http::alerts).layer(fleet))
            .route(
                "/alerts/{id}/acknowledge",
                ACKNOWLEDGE,
                post(http::acknowledge),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[NavEntry {
            section: "Administration",
            label: "GPU monitoring",
            path: "/admin/monitoring",
            permission: VIEW,
        }]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        vec![jobs::evaluate_alerts(self.fleet.clone())]
    }
}
