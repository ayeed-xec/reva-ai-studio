use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::routing::get;
use serde::Serialize;
use studio_plugin::{Caller, NavEntry, Permission, Routes};

pub(crate) const ID: &str = "shell";

#[derive(Clone)]
pub(crate) struct Navigation {
    entries: Arc<[(&'static str, NavEntry)]>,
}

#[derive(Serialize)]
pub(crate) struct NavResponse {
    entries: Vec<NavItem>,
}

#[derive(Serialize)]
struct NavItem {
    plugin: &'static str,
    label: &'static str,
    path: &'static str,
}

impl Navigation {
    pub(crate) fn new(entries: Vec<(&'static str, NavEntry)>) -> Self {
        Self {
            entries: entries.into(),
        }
    }
}

pub(crate) fn routes() -> Routes<Navigation> {
    Routes::new().route("/nav", Permission::SHELL_NAVIGATE, get(nav))
}

async fn nav(State(navigation): State<Navigation>, caller: Caller) -> Json<NavResponse> {
    let entries = navigation
        .entries
        .iter()
        .filter(|(_, entry)| caller.holds(entry.permission))
        .map(|&(plugin, entry)| NavItem {
            plugin,
            label: entry.label,
            path: entry.path,
        })
        .collect();
    Json(NavResponse { entries })
}
