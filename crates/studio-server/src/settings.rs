pub mod connections;
mod error;
pub mod features;
mod file;
pub mod langfuse;
mod overlay;
pub mod sign_in;
mod store;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use sqlx::PgPool;
use studio_auth::http::AuthState;
use studio_auth::secret::SecretSource;
use studio_observability::langfuse::Langfuse;
use studio_plugin::{Clock, NavEntry, Permission, Routes};
use tokio::sync::{Mutex, watch};
use url::Url;

use crate::live::Clients;

pub use connections::Connection;
pub use error::SettingsError;
pub use features::FeatureList;
pub use file::{FileConnection, FromFile};
pub use overlay::overlay;
pub use store::Saved;

pub(crate) const ID: &str = "settings";
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

pub const NAV: [NavEntry; 2] = [
    NavEntry {
        section: "Administration",
        label: "Sign-in",
        path: "/admin/settings/sign-in",
        permission: Permission::SETTINGS_MANAGE,
    },
    NavEntry {
        section: "Administration",
        label: "Connections",
        path: "/admin/settings/connections",
        permission: Permission::SETTINGS_MANAGE,
    },
];

#[derive(Clone)]
pub struct Settings {
    pub(crate) auth: AuthState,
    pub(crate) secrets: Arc<dyn SecretSource>,
    pub(crate) pool: PgPool,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) public_url: Url,
    pub(crate) from_file: Arc<FromFile>,
    pub(crate) emergency_admin: Option<String>,
    pub(crate) restart: Restart,
    pub(crate) http: reqwest::Client,
    pub(crate) langfuse: Option<Arc<Langfuse>>,
    pub(crate) reconnect: Option<Arc<Reconnect>>,
    pub(crate) saving: Arc<Mutex<()>>,
}

pub struct Reconnect {
    pub config_path: PathBuf,
    pub clients: Clients,
}

pub struct Setup {
    pub auth: AuthState,
    pub secrets: Arc<dyn SecretSource>,
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub public_url: Url,
    pub from_file: FromFile,
    pub emergency_admin: Option<String>,
    pub restart: Restart,
    pub reconnect: Option<Reconnect>,
}

#[derive(Clone)]
pub struct Restart(Arc<watch::Sender<bool>>);

impl Restart {
    pub fn new() -> Self {
        Self(Arc::new(watch::channel(false).0))
    }

    pub fn requested(&self) -> bool {
        *self.0.borrow()
    }

    pub async fn wait(&self) {
        let mut asked = self.0.subscribe();
        let _ = asked.wait_for(|asked| *asked).await;
    }

    fn request(&self) {
        self.0.send_replace(true);
    }
}

impl Default for Restart {
    fn default() -> Self {
        Self::new()
    }
}

impl Settings {
    pub fn new(setup: Setup) -> Result<Self, SettingsError> {
        Ok(Self {
            http: reqwest::Client::builder().timeout(CHECK_TIMEOUT).build()?,
            auth: setup.auth,
            secrets: setup.secrets,
            pool: setup.pool,
            clock: setup.clock,
            public_url: setup.public_url,
            from_file: Arc::new(setup.from_file),
            emergency_admin: setup.emergency_admin,
            restart: setup.restart,
            langfuse: None,
            reconnect: setup.reconnect.map(Arc::new),
            saving: Arc::new(Mutex::new(())),
        })
    }

    #[must_use]
    pub fn with_langfuse(mut self, langfuse: Arc<Langfuse>) -> Self {
        self.langfuse = Some(langfuse);
        self
    }
}

pub(crate) fn routes() -> Routes<Settings> {
    let manage = Permission::SETTINGS_MANAGE;
    Routes::new()
        .route("/sign-in", manage, get(sign_in::view).put(sign_in::save))
        .route("/sign-in/test", manage, post(sign_in::test))
        .route("/sign-in/turn-on", manage, post(sign_in::turn_on))
        .route("/sign-in/rules", manage, put(sign_in::save_rules))
        .route(
            "/sign-in/groups/{group}",
            manage,
            put(sign_in::map_group).delete(sign_in::unmap_group),
        )
        .route("/connections", manage, get(connections::list))
        .route("/connections/{connection}", manage, put(connections::save))
        .route(
            "/connections/{connection}/check",
            manage,
            post(connections::check),
        )
        .route("/langfuse", manage, get(langfuse::view).put(langfuse::save))
        .route("/langfuse/check", manage, post(langfuse::check))
        .route("/restart", manage, post(restart))
}

async fn restart(State(settings): State<Settings>) -> StatusCode {
    tracing::warn!("an administrator asked the studio to restart");
    settings.restart.request();
    StatusCode::ACCEPTED
}
