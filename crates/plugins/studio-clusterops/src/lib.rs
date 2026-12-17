#![forbid(unsafe_code)]

mod access;
mod actions;
mod areas;
pub mod config;
mod current;
mod error;
mod http;
mod models;
mod monitoring;
mod namespaces;
mod nodes;
mod objects;
mod readiness;
mod runbooks;
mod service;
mod serving;
mod sessions;
mod storage;
mod store;
mod troubleshoot;

use std::sync::{Arc, RwLock};

use axum::routing::{delete, get, post, put};
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, Routes};

pub use crate::access::{cluster_username, is_active};
use crate::config::Console;
use crate::current::Current;
pub use crate::current::SharedConsole;
pub use crate::monitoring::{AlertView, firing_alerts};

pub const READ: Permission = Permission::new("clusterops.read");
pub const WRITE: Permission = Permission::new("clusterops.write");
pub const HIGH_RISK: Permission = Permission::new("clusterops.high_risk");

pub const PERMISSIONS: &[Permission] = &[READ, WRITE, HIGH_RISK];

pub struct Clusterops {
    console: SharedConsole,
}

impl Clusterops {
    pub fn new(console: Console) -> Self {
        Self::sharing(Arc::new(RwLock::new(Arc::new(console))))
    }

    pub fn sharing(console: SharedConsole) -> Self {
        Self { console }
    }
}

fn model_routes(console: &Current, routes: Routes) -> Routes {
    routes
        .route(
            "/models/uploads",
            READ,
            get(models::uploads::list).layer(console.clone()),
        )
        .route(
            "/models/uploads",
            WRITE,
            post(models::uploads::start).layer(console.clone()),
        )
        .route(
            "/models/uploads/{id}",
            WRITE,
            delete(models::uploads::discard).layer(console.clone()),
        )
        .route(
            "/models/uploads/{id}/parts",
            WRITE,
            put(models::uploads::part).layer(console.clone()),
        )
        .route(
            "/serving/answers/{tier}",
            READ,
            get(serving::answers).layer(console.clone()),
        )
        .route(
            "/readiness",
            READ,
            get(readiness::check).layer(console.clone()),
        )
}

fn account_changes(console: &Current, routes: Routes) -> Routes {
    routes
        .route(
            "/access/accounts/{user}/role",
            Permission::ROLES_MANAGE,
            put(access::changes::replace_role).layer(console.clone()),
        )
        .route(
            "/access/accounts/{user}/sign-in",
            Permission::ROLES_MANAGE,
            put(access::changes::set_sign_in).layer(console.clone()),
        )
}

impl Plugin for Clusterops {
    fn id(&self) -> &'static str {
        "clusterops"
    }

    fn title(&self) -> &'static str {
        "Cluster console"
    }

    fn summary(&self) -> &'static str {
        "Lets cluster administrators see and change GPU cluster workloads."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn routes(&self) -> Routes {
        let console = Current(Arc::clone(&self.console));
        model_routes(&console, account_changes(&console, Routes::new()))
            .route("/areas", READ, get(http::areas).layer(console.clone()))
            .route("/nodes", READ, get(nodes::servers).layer(console.clone()))
            .route(
                "/nodes/{name}",
                READ,
                get(nodes::server_detail).layer(console.clone()),
            )
            .route(
                "/namespaces",
                READ,
                get(namespaces::spaces).layer(console.clone()),
            )
            .route(
                "/monitoring/alerts",
                READ,
                get(monitoring::alerts).layer(console.clone()),
            )
            .route(
                "/monitoring/checks",
                READ,
                get(monitoring::checks).layer(console.clone()),
            )
            .route(
                "/monitoring/links",
                READ,
                get(monitoring::links).layer(console.clone()),
            )
            .route(
                "/troubleshoot/programs",
                READ,
                get(troubleshoot::programs).layer(console.clone()),
            )
            .route(
                "/troubleshoot/programs/{namespace}/{name}",
                READ,
                get(troubleshoot::program).layer(console.clone()),
            )
            .route(
                "/troubleshoot/programs/{namespace}/{name}/log",
                READ,
                get(troubleshoot::log).layer(console.clone()),
            )
            .route(
                "/access/accounts",
                READ,
                get(access::accounts).layer(console.clone()),
            )
            .route(
                "/access/accounts/{user}",
                WRITE,
                put(access::switch).layer(console.clone()),
            )
            .route(
                "/sessions",
                READ,
                get(sessions::list).layer(console.clone()),
            )
            .route(
                "/sessions/capacity",
                READ,
                get(sessions::capacity).layer(console.clone()),
            )
            .route(
                "/sessions/settings",
                READ,
                get(sessions::settings).layer(console.clone()),
            )
            .route(
                "/storage/volumes",
                READ,
                get(storage::volumes).layer(console.clone()),
            )
            .route("/models", READ, get(models::files).layer(console.clone()))
            .route(
                "/serving",
                READ,
                get(serving::overview).layer(console.clone()),
            )
            .route(
                "/serving/changes/{id}",
                WRITE,
                post(serving::step).layer(console.clone()),
            )
            .route(
                "/actions/preview",
                WRITE,
                post(http::preview).layer(console.clone()),
            )
            .route("/actions/apply", WRITE, post(http::apply).layer(console))
            .route("/actions/history", READ, get(http::history))
            .route("/runbooks", READ, get(http::runbooks))
            .route("/runbooks/runs", WRITE, post(http::start_run))
            .route(
                "/runbooks/runs/{id}/next-step",
                WRITE,
                post(http::finish_step),
            )
    }

    fn jobs(&self) -> Vec<JobHandler> {
        vec![models::copy::handler(Arc::clone(&self.console))]
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[NavEntry {
            section: "Administration",
            label: "Cluster console",
            path: "/clusterops",
            permission: READ,
        }]
    }
}
