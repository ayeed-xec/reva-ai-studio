#![forbid(unsafe_code)]

mod addons;
mod admin;
mod cron;
mod delivery;
mod domain;
mod error;
mod host_api;
mod keys;
mod limit;
mod manifest;
mod permissions;
mod proxy;
mod service;
mod store;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use sqlx::PgPool;
use studio_plugin::{Clock, Features, NavEntry, Permission};
use time::UtcOffset;
use url::Url;

pub use addons::{AddOns, FACULTY_INSTALL, ID};
pub use admin::routes as admin_routes;
pub use delivery::{forward_grades_released, forward_lab_published};
pub use error::ExtensionError;
pub use host_api::{
    authenticate, delete_value, get_health, get_user, get_value, publish_event, put_value,
    signing_keys,
};
pub use keys::{InstallationSecrets, KeyError, SigningKeyConfig, SigningKeys};
pub use manifest::HOST_EVENTS;
pub use proxy::proxy;

use crate::limit::RateLimit;

const ADMIN_CONFIGURE: Permission = Permission::new("admin.configure");

pub const NAV: [NavEntry; 2] = [
    NavEntry {
        section: "Add-ons",
        label: "Add-ons",
        path: "/addons",
        permission: Permission::SHELL_NAVIGATE,
    },
    NavEntry {
        section: "Administration",
        label: "Manage add-ons",
        path: "/admin/addons",
        permission: ADMIN_CONFIGURE,
    },
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionsConfig {
    pub signing_keys: Vec<SigningKeyConfig>,
    pub secret_file: PathBuf,
    #[serde(default)]
    pub schedule_utc_offset_minutes: i16,
}

#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error(transparent)]
    Keys(#[from] KeyError),
    #[error("extensions.schedule_utc_offset_minutes must be between -1439 and 1439")]
    Offset,
    #[error("the HTTP client for extensions could not be built: {0}")]
    Client(#[from] reqwest::Error),
}

pub struct Setup {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub public_url: Url,
    pub keys: SigningKeys,
    pub secrets: InstallationSecrets,
    pub schedule_offset: UtcOffset,
    pub core_ids: Vec<String>,
    pub features: Features,
}

#[derive(Clone)]
pub struct Extensions(Arc<Host>);

pub(crate) struct Host {
    pool: PgPool,
    clock: Arc<dyn Clock>,
    issuer: String,
    keys: SigningKeys,
    secrets: InstallationSecrets,
    http: reqwest::Client,
    schedule_offset: UtcOffset,
    core_ids: Vec<String>,
    limit: RateLimit,
    features: Features,
}

impl Extensions {
    pub fn from_config(
        config: &ExtensionsConfig,
        pool: PgPool,
        clock: Arc<dyn Clock>,
        public_url: Url,
        core_ids: Vec<String>,
        features: Features,
    ) -> Result<Self, SetupError> {
        let schedule_offset =
            UtcOffset::from_whole_seconds(i32::from(config.schedule_utc_offset_minutes) * 60)
                .map_err(|_| SetupError::Offset)?;
        Self::new(Setup {
            pool,
            clock,
            public_url,
            keys: SigningKeys::load(&config.signing_keys)?,
            secrets: InstallationSecrets::load(&config.secret_file)?,
            schedule_offset,
            core_ids,
            features,
        })
    }

    pub fn new(setup: Setup) -> Result<Self, SetupError> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .build()?;
        Ok(Self(Arc::new(Host {
            pool: setup.pool,
            clock: setup.clock,
            issuer: setup.public_url.as_str().trim_end_matches('/').to_owned(),
            keys: setup.keys,
            secrets: setup.secrets,
            http,
            schedule_offset: setup.schedule_offset,
            core_ids: setup.core_ids,
            limit: RateLimit::default(),
            features: setup.features,
        })))
    }

    pub fn is_on(&self) -> bool {
        self.0.features.is_on(ID)
    }

    pub fn audits_itself(path: &str) -> bool {
        path.starts_with("/api/ext/") || path.starts_with("/api/extensions/v1/")
    }
}
