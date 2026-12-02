#![forbid(unsafe_code)]

mod http;

use std::sync::Arc;

use axum::Extension;
use axum::routing::get;
use studio_plugin::{NavEntry, Permission, Plugin, Routes};
use studio_ports::gpu::GpuDevice;
use studio_ports::metrics::MetricsSource;

pub const VIEW: Permission = Permission::new("monitoring.view");

pub struct Monitoring {
    fleet: Arc<http::Fleet>,
}

impl Monitoring {
    pub fn new(metrics: Arc<dyn MetricsSource>, devices: Vec<GpuDevice>) -> Self {
        Self {
            fleet: Arc::new(http::Fleet { metrics, devices }),
        }
    }
}

impl Plugin for Monitoring {
    fn id(&self) -> &'static str {
        "monitoring"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[VIEW]
    }

    fn routes(&self) -> Routes {
        Routes::new().route(
            "/gpus",
            VIEW,
            get(http::gpus).layer(Extension(Arc::clone(&self.fleet))),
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
}
