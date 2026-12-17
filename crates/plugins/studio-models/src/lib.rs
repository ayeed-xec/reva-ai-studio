#![forbid(unsafe_code)]

pub mod booking;
pub mod config;
mod domain;
mod download;
mod engine;
mod engines;
mod error;
pub mod files;
mod http;
mod publish;
mod service;
mod store;
mod view;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post, put};
use sqlx::PgPool;
use studio_auth::secret::SecretSource;
use studio_compute::provider::ComputeProvider;
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, PolicyField, Routes};
use studio_ports::inference::InferenceBackend;

pub use crate::config::{ModelsConfig, PublishConfig, Settings, SettingsError};
pub use crate::domain::{RequestState, Step};
pub use crate::engines::{Engines, EnginesError, PrivateEngine};
pub use crate::files::hub::HubError;

use crate::booking::Bookings;
use crate::download::DownloadJob;
use crate::files::hub::Hub;
use crate::files::shelf::Shelf;
use crate::service::Desk;

pub const OWN: Permission = Permission::new("models.own");
pub const REVIEW: Permission = Permission::new("models.review");

pub const PERMISSIONS: &[Permission] = &[OWN, REVIEW];

pub const STUDENT_PUBLISHING: PolicyField = PolicyField::flag(
    "models.student_publishing",
    "Researchers can ask to share their models with students",
    "When this is off, researchers can ask only to share their own models with other researchers. An administrator still approves every request.",
    false,
);

const MAX_GIB: i64 = 10_240;

fn gib(key: &'static str, label: &'static str, help: &'static str, default: u32) -> PolicyField {
    let default = i64::from(default);
    PolicyField::number(key, label, help, (1, default.max(MAX_GIB)), default, "GiB")
}

pub struct Models {
    desk: Arc<Desk>,
    policies: &'static [PolicyField],
}

pub struct ModelsParts {
    pub compute: Arc<dyn ComputeProvider>,
    pub bookings: Arc<dyn Bookings>,
    pub secrets: Arc<dyn SecretSource>,
    pub inference: Arc<dyn InferenceBackend>,
}

impl Models {
    pub fn new(settings: Settings, parts: ModelsParts) -> Result<Self, HubError> {
        let quota = gib(
            "models.quota_gib",
            "Model storage for each researcher",
            "How much each researcher may keep in their own models. Starts at the amount in the server configuration file (ask IT to change it).",
            settings.quota_gib,
        );
        let largest = gib(
            "models.max_model_gib",
            "Largest model a researcher can add",
            "Models larger than this cannot be downloaded or uploaded. Starts at the size in the server configuration file (ask IT to change it).",
            settings.max_model_gib,
        );
        Ok(Self {
            desk: Arc::new(Desk {
                shelf: Shelf::new(settings.root()),
                hub: Hub::new(settings.hub.clone())?,
                settings,
                compute: parts.compute,
                bookings: parts.bookings,
                secrets: parts.secrets,
                inference: parts.inference,
                quota,
                largest,
            }),
            policies: Box::leak(Box::new([STUDENT_PUBLISHING, largest, quota])),
        })
    }

    pub fn engines(&self, pool: PgPool) -> Engines {
        Engines::new(pool, Arc::clone(&self.desk))
    }
}

impl Plugin for Models {
    fn id(&self) -> &'static str {
        "models"
    }

    fn title(&self) -> &'static str {
        "Researcher models"
    }

    fn summary(&self) -> &'static str {
        "Researchers add their own models from Hugging Face or their computer, test them privately on their booked GPU, and ask an administrator to share them."
    }

    fn policies(&self) -> &'static [PolicyField] {
        self.policies
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn routes(&self) -> Routes {
        let desk = Extension(Arc::clone(&self.desk));
        Routes::new()
            .route(
                "/models",
                OWN,
                get(http::list).post(http::create).layer(desk.clone()),
            )
            .route(
                "/models/{id}",
                OWN,
                get(http::detail).delete(http::delete).layer(desk.clone()),
            )
            .route(
                "/models/{id}/files/{*path}",
                OWN,
                put(http::receive).layer(desk.clone()),
            )
            .route(
                "/models/{id}/finish",
                OWN,
                post(http::finish).layer(desk.clone()),
            )
            .route("/models/{id}/retry", OWN, post(http::retry))
            .route(
                "/models/{id}/engine",
                OWN,
                post(http::start_engine).layer(desk.clone()),
            )
            .route(
                "/models/{id}/requests",
                OWN,
                post(http::request).layer(desk.clone()),
            )
            .route(
                "/token",
                OWN,
                put(http::save_token)
                    .delete(http::forget_token)
                    .layer(desk.clone()),
            )
            .route(
                "/engines/{id}/stop",
                OWN,
                post(http::stop_engine).layer(desk.clone()),
            )
            .route("/requests/{id}/withdraw", OWN, post(http::withdraw))
            .route("/requests", REVIEW, get(http::review).layer(desk.clone()))
            .route(
                "/requests/{id}/approve",
                REVIEW,
                post(http::approve).layer(desk),
            )
            .route("/requests/{id}/decline", REVIEW, post(http::decline))
            .route("/requests/{id}/unpublish", REVIEW, post(http::unpublish))
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[NavEntry {
            section: "Compute",
            label: "My models",
            path: "/my-models",
            permission: OWN,
        }]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        let desk = Arc::clone(&self.desk);
        vec![JobHandler::new(move |job: DownloadJob, state| {
            let desk = Arc::clone(&desk);
            async move { download::run(&state, &desk, job).await }
        })]
    }
}
