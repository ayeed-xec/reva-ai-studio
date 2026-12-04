#![forbid(unsafe_code)]

pub mod config;
mod domain;
mod drive;
mod error;
mod files;
mod http;
mod intake;
mod library;
mod onedrive;
mod preview;
mod service;
mod store;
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

use crate::drive::{ImportJob, Linked};
use crate::files::Shelf;
use crate::onedrive::OneDrive;
use crate::service::Desk;

pub const USE: Permission = Permission::new("datasets.use");
pub const STORE_MORE: Permission = Permission::new("datasets.store_more");
pub const PUBLISH: Permission = Permission::new("datasets.publish");
pub const OVERSEE: Permission = Permission::new("datasets.oversee");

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
    "When this is off, nobody can connect OneDrive or start a copy from it. Copies already running finish.",
    true,
);

const MAX_QUOTA_GIB: i64 = 10_240;

fn quota(key: &'static str, label: &'static str, help: &'static str, gib: u32) -> PolicyField {
    let gib = i64::from(gib);
    PolicyField::number(key, label, help, (1, gib.max(MAX_QUOTA_GIB)), gib, "GiB")
}

pub struct Datasets {
    desk: Arc<Desk>,
    policies: &'static [PolicyField],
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
            "What each student may keep before asking for more. Starts at student_quota_gib in studio.toml.",
            settings.student_gib,
        );
        let researcher_quota = quota(
            "datasets.researcher_quota_gib",
            "Storage for each researcher, faculty member and admin",
            "What each person with the larger allowance may keep before asking for more. Starts at researcher_quota_gib in studio.toml.",
            settings.researcher_gib,
        );
        Ok(Self {
            desk: Arc::new(Desk {
                shelf: Shelf::new(&settings.root),
                settings,
                roster,
                onedrive,
                student_quota,
                researcher_quota,
            }),
            policies: Box::leak(Box::new([
                STUDENTS_SHARE,
                ONEDRIVE,
                student_quota,
                researcher_quota,
            ])),
        })
    }
}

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

    fn policies(&self) -> &'static [PolicyField] {
        self.policies
    }

    fn permissions(&self) -> &'static [Permission] {
        &[USE, STORE_MORE, PUBLISH, OVERSEE]
    }

    fn routes(&self) -> Routes {
        let desk = Extension(Arc::clone(&self.desk));
        Routes::new()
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
            .route("/datasets/{id}/hide", PUBLISH, post(http::hide))
            .route("/datasets/{id}/show", PUBLISH, post(http::show))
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
            .route("/usage", OVERSEE, get(http::usage))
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
        let desk = Arc::clone(&self.desk);
        vec![JobHandler::new(move |job: ImportJob, state| {
            let desk = Arc::clone(&desk);
            async move { drive::run_import(&state, &desk, job.import).await }
        })]
    }
}
