#![forbid(unsafe_code)]

pub mod config;
mod domain;
mod drive;
mod error;
mod files;
mod http;
mod intake;
mod library;
mod library_import;
mod onedrive;
mod preview;
mod service;
mod store;
mod sync;
mod syncing;
mod view;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{delete, get, post, put};
use studio_auth::secret::SecretSource;
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, PolicyField, Routes};
use studio_ports::roster::Roster;
use url::Url;

pub use crate::config::{DatasetsConfig, OneDriveConfig, Settings, SettingsError};
pub use crate::intake::{Intake, IntakeDetails, IntakeError, Kept, Opened, Room};
pub use crate::library::Library;
pub use crate::onedrive::EntraApp;
pub use crate::syncing::{SYNC_PATH, SyncAccess, sync_token_owner};

use crate::drive::{ImportJob, Linked};
use crate::files::Shelf;
use crate::onedrive::OneDrive;
use crate::service::Desk;
use crate::syncing::{Mirror, SyncPass};

pub const USE: Permission = Permission::new("datasets.use");
pub const STORE_MORE: Permission = Permission::new("datasets.store_more");
pub const PUBLISH: Permission = Permission::new("datasets.publish");
pub const OVERSEE: Permission = Permission::new("datasets.oversee");

pub const PERMISSIONS: &[Permission] = &[USE, STORE_MORE, PUBLISH, OVERSEE];

pub const CALLBACK_PATH: &str = "/api/datasets/onedrive/callback";

pub const STUDENTS_SHARE: PolicyField = PolicyField::flag(
    "datasets.students_share",
    "Students can share datasets",
    "When this is off, students can keep new datasets only as Mine: private. Datasets they already shared stay shared.",
    true,
);

pub const ONEDRIVE: PolicyField = PolicyField::flag(
    "datasets.onedrive",
    "People can import from OneDrive",
    "When this is off, nobody can connect OneDrive or start a copy from it. Copies already running finish, and people already connected can still disconnect.",
    true,
);

const MAX_QUOTA_GIB: i64 = 10_240;

fn quota(key: &'static str, label: &'static str, help: &'static str, gib: u32) -> PolicyField {
    let gib = i64::from(gib);
    PolicyField::number(key, label, help, (1, gib.max(MAX_QUOTA_GIB)), gib, "GiB")
}

pub struct Datasets {
    desk: Arc<Desk>,
    policies: [PolicyField; 4],
}

fn copy_routes(routes: Routes, desk: &Extension<Arc<Desk>>) -> Routes {
    routes
        .route(
            "/datasets/{id}/aidaptiv",
            STORE_MORE,
            put(http::add_to_aidaptiv)
                .delete(http::remove_from_aidaptiv)
                .layer(desk.clone()),
        )
        .route(
            "/datasets/{id}/sync/retry",
            USE,
            post(http::retry_sync).layer(desk.clone()),
        )
        .route(
            "/sync/files",
            USE,
            get(http::sync_files).layer(desk.clone()),
        )
}

pub struct OneDriveAccess {
    pub app: EntraApp,
    pub redirect: Url,
    pub secrets: Arc<dyn SecretSource>,
}

#[derive(Debug, thiserror::Error)]
#[error("the OneDrive client could not be set up: {0}")]
pub struct OneDriveSetupError(String);

impl Datasets {
    pub fn new(
        settings: Settings,
        roster: Arc<dyn Roster>,
        onedrive: Option<OneDriveAccess>,
    ) -> Result<Self, OneDriveSetupError> {
        let onedrive = match (settings.onedrive.clone(), onedrive) {
            (Some(endpoints), Some(access)) => Some(Linked {
                client: OneDrive::new(access.app, endpoints, access.redirect)
                    .map_err(|error| OneDriveSetupError(error.to_string()))?,
                secrets: access.secrets,
            }),
            _ => None,
        };
        let student_quota = quota(
            "datasets.student_quota_gib",
            "Storage for each student",
            "What each student may keep before asking for more. Starts at the amount in the server configuration file (ask IT to change it).",
            settings.student_gib,
        );
        let researcher_quota = quota(
            "datasets.researcher_quota_gib",
            "Storage for each researcher, faculty member and admin",
            "What each person with the larger allowance may keep before asking for more. Starts at the amount in the server configuration file (ask IT to change it).",
            settings.researcher_gib,
        );
        Ok(Self {
            desk: Arc::new(Desk {
                shelf: Shelf::new(&settings.root),
                settings,
                roster,
                onedrive,
                mirror: None,
                student_quota,
                researcher_quota,
            }),
            policies: [STUDENTS_SHARE, ONEDRIVE, student_quota, researcher_quota],
        })
    }

    pub fn with_sync(mut self, access: SyncAccess) -> Result<Self, SyncSetupError> {
        let mirror = Mirror::new(access).map_err(|error| SyncSetupError(error.to_string()))?;
        let desk = Arc::get_mut(&mut self.desk)
            .ok_or_else(|| SyncSetupError("the plugin is already in use".to_owned()))?;
        desk.mirror = Some(mirror);
        Ok(self)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the copy of datasets to the GPU cluster could not be set up: {0}")]
pub struct SyncSetupError(String);

impl Plugin for Datasets {
    fn id(&self) -> &'static str {
        "datasets"
    }

    fn title(&self) -> &'static str {
        "Datasets"
    }

    fn summary(&self) -> &'static str {
        "People keep datasets, share them, use them in notebooks and jobs, and copy them from OneDrive."
    }

    fn policies(&self) -> &[PolicyField] {
        &self.policies
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn routes(&self) -> Routes {
        let desk = Extension(Arc::clone(&self.desk));
        let routes = Routes::new()
            .route(
                "/datasets",
                USE,
                get(http::list).post(http::create).layer(desk.clone()),
            )
            .route(
                "/datasets/{id}",
                USE,
                get(http::detail)
                    .put(http::update)
                    .delete(http::delete)
                    .layer(desk.clone()),
            )
            .route(
                "/datasets/{id}/versions",
                USE,
                post(http::add_version).layer(desk.clone()),
            )
            .route(
                "/datasets/{id}/preview",
                USE,
                get(http::preview).layer(desk.clone()),
            )
            .route(
                "/datasets/{id}/versions/{version}/images/{*name}",
                USE,
                get(http::image).layer(desk.clone()),
            )
            .route(
                "/datasets/{id}/notebook",
                USE,
                put(http::add_to_notebook)
                    .delete(http::remove_from_notebook)
                    .layer(desk.clone()),
            )
            .route(
                "/datasets/{id}/hide",
                PUBLISH,
                post(http::hide).layer(desk.clone()),
            )
            .route(
                "/datasets/{id}/show",
                PUBLISH,
                post(http::show).layer(desk.clone()),
            );
        copy_routes(routes, &desk)
            .route(
                "/uploads",
                USE,
                post(http::start_upload).layer(desk.clone()),
            )
            .route(
                "/uploads/{id}",
                USE,
                delete(http::discard_upload).layer(desk.clone()),
            )
            .route(
                "/uploads/{id}/files/{*name}",
                USE,
                put(http::receive_file).layer(desk.clone()),
            )
            .route("/storage", USE, get(http::storage).layer(desk.clone()))
            .route(
                "/storage/requests",
                USE,
                post(http::request_storage).layer(desk.clone()),
            )
            .route("/requests", OVERSEE, get(http::requests))
            .route("/requests/{id}/approve", OVERSEE, post(http::approve))
            .route("/requests/{id}/decline", OVERSEE, post(http::decline))
            .route("/usage", OVERSEE, get(http::usage).layer(desk.clone()))
            .route(
                "/onedrive",
                USE,
                get(http::onedrive)
                    .delete(http::disconnect)
                    .layer(desk.clone()),
            )
            .route(
                "/onedrive/connect",
                USE,
                post(http::connect).layer(desk.clone()),
            )
            .route(
                "/onedrive/callback",
                USE,
                get(http::callback).layer(desk.clone()),
            )
            .route("/onedrive/items", USE, get(http::items).layer(desk.clone()))
            .route(
                "/onedrive/imports",
                USE,
                get(http::imports).post(http::start_import).layer(desk),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Learn",
                label: "Datasets",
                path: "/datasets",
                permission: USE,
            },
            NavEntry {
                section: "Administration",
                label: "Dataset storage",
                path: "/admin/datasets",
                permission: OVERSEE,
            },
        ]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        let imports = Arc::clone(&self.desk);
        let syncs = Arc::clone(&self.desk);
        vec![
            JobHandler::new(move |job: ImportJob, state| {
                let desk = Arc::clone(&imports);
                async move { drive::run_import(&state, &desk, job.import).await }
            }),
            JobHandler::new(move |pass: SyncPass, state| {
                let desk = Arc::clone(&syncs);
                async move { syncing::run_pass(&state, &desk, &pass).await }
            }),
        ]
    }
}
