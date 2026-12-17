#![forbid(unsafe_code)]

mod audit;
mod backups;
mod catalogue;
mod error;
mod http;
mod people;
mod service;
mod settings;
mod store;
mod summary;
mod switch;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};
use studio_ports::inference::InferenceBackend;

pub const CONFIGURE: Permission = Permission::new("admin.configure");
pub const VIEW_AUDIT: Permission = Permission::new("admin.view_audit");
pub const VIEW_BACKUPS: Permission = Permission::new("admin.view_backups");

pub const PERMISSIONS: &[Permission] = &[CONFIGURE, VIEW_AUDIT, VIEW_BACKUPS];

pub struct Admin {
    inference: Arc<dyn InferenceBackend>,
}

impl Admin {
    pub fn new(inference: Arc<dyn InferenceBackend>) -> Self {
        Self { inference }
    }
}

impl Plugin for Admin {
    fn id(&self) -> &'static str {
        "admin"
    }

    fn title(&self) -> &'static str {
        "Studio administration"
    }

    fn summary(&self) -> &'static str {
        "The audit log, the model catalogue and the studio settings page."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn routes(&self) -> Routes {
        let inference = Extension(Arc::clone(&self.inference));
        Routes::new()
            .route(
                "/settings",
                CONFIGURE,
                get(http::settings).put(http::save_settings),
            )
            .route("/contact", Permission::SHELL_NAVIGATE, get(http::contact))
            .route(
                "/models",
                CONFIGURE,
                get(http::catalogue).layer(inference.clone()),
            )
            .route(
                "/model-switches",
                CONFIGURE,
                get(http::switches)
                    .post(http::request_switch)
                    .layer(inference),
            )
            .route(
                "/model-switches/{id}/resolution",
                CONFIGURE,
                post(http::resolve_switch),
            )
            .route("/audit", VIEW_AUDIT, get(http::audit))
            .route("/audit/actors", VIEW_AUDIT, get(http::actors))
            .route("/audit/export", VIEW_AUDIT, get(http::export_audit))
            .route("/backups", VIEW_BACKUPS, get(http::backups))
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Administration",
                label: "Settings",
                path: "/admin/settings",
                permission: CONFIGURE,
            },
            NavEntry {
                section: "Administration",
                label: "Model catalogue",
                path: "/admin/models",
                permission: CONFIGURE,
            },
            NavEntry {
                section: "Administration",
                label: "Audit log",
                path: "/admin/audit",
                permission: VIEW_AUDIT,
            },
            NavEntry {
                section: "Administration",
                label: "Backups",
                path: "/admin/backups",
                permission: VIEW_BACKUPS,
            },
        ]
    }
}
