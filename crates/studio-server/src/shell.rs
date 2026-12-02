use std::sync::Arc;

use axum::extract::State;
use axum::routing::get;
use axum::{Extension, Json};
use serde::Serialize;
use studio_auth::persona::Persona;
use studio_auth::session::Principal;
use studio_plugin::{Caller, NavEntry, Permission, Routes};

pub(crate) const ID: &str = "shell";

const HOME: NavItem = NavItem {
    plugin: "home",
    label: "Home",
    path: "/",
};

#[derive(Clone)]
pub(crate) struct Navigation {
    entries: Arc<[(&'static str, NavEntry)]>,
}

#[derive(Serialize)]
pub(crate) struct ShellNav {
    person: Person,
    sections: Vec<Section>,
}

#[derive(Serialize)]
struct Person {
    display_name: String,
    persona: Persona,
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
    pub(crate) fn new(entries: Vec<(&'static str, NavEntry)>) -> Self {
        Self {
            entries: entries.into(),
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
    for &(plugin, entry) in navigation
        .entries
        .iter()
        .filter(|(_, entry)| caller.holds(entry.permission))
    {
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
    Json(ShellNav {
        person: Person {
            display_name: principal.display_name,
            persona: principal.persona,
        },
        sections,
    })
}
