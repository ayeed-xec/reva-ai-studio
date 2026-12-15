use std::sync::Arc;

use crate::settings::features;
use axum::extract::State;
use axum::routing::get;
use axum::{Extension, Json};
use serde::Serialize;
use studio_auth::session::Principal;
use studio_plugin::{Caller, Features, NavEntry, Permission, Routes};

pub(crate) const ID: &str = "shell";

const SECTION_ORDER: [&str; 9] = [
    "Learn",
    "AI",
    "Teaching",
    "Evaluation",
    "Compute",
    "Account",
    "Administration",
    "Advanced",
    "About",
];

const HOME: NavItem = NavItem {
    plugin: "home",
    label: "Home",
    path: "/",
};

#[derive(Clone)]
pub(crate) struct Navigation {
    entries: Arc<[(&'static str, NavEntry)]>,
    features: Features,
}

#[derive(Serialize)]
pub(crate) struct ShellNav {
    person: Person,
    sections: Vec<Section>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    off: Vec<&'static str>,
}

#[derive(Serialize)]
struct Person {
    display_name: String,
    roles: Vec<String>,
}

#[derive(Serialize)]
struct Section {
    title: Option<&'static str>,
    entries: Vec<NavItem>,
}

#[derive(Serialize)]
struct NavItem {
    plugin: &'static str,
    label: &'static str,
    path: &'static str,
}

impl Navigation {
    pub(crate) fn new(entries: Vec<(&'static str, NavEntry)>, features: Features) -> Self {
        Self {
            entries: entries.into(),
            features,
        }
    }
}

pub(crate) fn routes() -> Routes<Navigation> {
    Routes::new().route("/nav", Permission::SHELL_NAVIGATE, get(nav))
}

async fn nav(
    State(navigation): State<Navigation>,
    Extension(principal): Extension<Principal>,
    caller: Caller,
) -> Json<ShellNav> {
    let mut sections = vec![Section {
        title: None,
        entries: vec![HOME],
    }];
    for &(plugin, entry) in navigation.entries.iter().filter(|(plugin, entry)| {
        features::shows(&navigation.features, plugin) && caller.holds(entry.permission)
    }) {
        let item = NavItem {
            plugin,
            label: entry.label,
            path: entry.path,
        };
        match sections
            .iter_mut()
            .find(|section| section.title == Some(entry.section))
        {
            Some(section) => section.entries.push(item),
            None => sections.push(Section {
                title: Some(entry.section),
                entries: vec![item],
            }),
        }
    }
    let mut off: Vec<&'static str> = navigation
        .entries
        .iter()
        .filter(|(plugin, _)| !navigation.features.is_on(plugin))
        .map(|(plugin, _)| *plugin)
        .collect();
    if !navigation.features.is_on(features::RESEARCHER_PHASE) {
        off.push(features::RESEARCHER_PHASE);
    }
    off.sort_unstable();
    off.dedup();
    sections.sort_by_key(|section| {
        section.title.map(|title| {
            SECTION_ORDER
                .iter()
                .position(|known| *known == title)
                .unwrap_or(SECTION_ORDER.len())
        })
    });
    Json(ShellNav {
        person: Person {
            display_name: principal.display_name,
            roles: principal.roles,
        },
        sections,
        off,
    })
}
