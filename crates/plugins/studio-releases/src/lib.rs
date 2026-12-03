#![forbid(unsafe_code)]

mod http;

use std::sync::Arc;

use axum::Extension;
use axum::routing::get;
use serde::{Deserialize, Serialize};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};

pub const VIEW: Permission = Permission::new("releases.view");

const BUNDLED: &str = include_str!("../releases.toml");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReleasePlan {
    pub releases: Vec<Release>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub id: String,
    pub tag: String,
    pub theme: String,
    pub work_packages: String,
    pub demo: String,
    pub state: ReleaseState,
    #[serde(default)]
    pub features: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseState {
    Planned,
    InProgress,
    Released,
}

pub struct Releases {
    plan: Arc<ReleasePlan>,
}

impl Releases {
    pub fn bundled() -> Result<Self, toml::de::Error> {
        Ok(Self {
            plan: Arc::new(toml::from_str(BUNDLED)?),
        })
    }

    pub fn plan(&self) -> &ReleasePlan {
        &self.plan
    }
}

impl Plugin for Releases {
    fn id(&self) -> &'static str {
        "releases"
    }

    fn title(&self) -> &'static str {
        "What's built"
    }

    fn summary(&self) -> &'static str {
        "Shows what is new in each release of the studio."
    }

    fn permissions(&self) -> &'static [Permission] {
        &[VIEW]
    }

    fn routes(&self) -> Routes {
        Routes::new().route(
            "/status",
            VIEW,
            get(http::status).layer(Extension(Arc::clone(&self.plan))),
        )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[NavEntry {
            section: "About",
            label: "What's built",
            path: "/releases",
            permission: VIEW,
        }]
    }
}
