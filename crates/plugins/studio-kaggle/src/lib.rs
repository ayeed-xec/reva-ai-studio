#![forbid(unsafe_code)]

mod account;
mod api;
pub mod config;
mod error;
mod http;
mod imports;
mod ports;
mod runs;
mod store;
mod unzip;
mod view;

use std::sync::Arc;

use axum::Extension;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::routing::get;
use studio_auth::secret::SecretSource;
use studio_plugin::{JobHandler, Permission, Plugin, PolicyField, Routes};
use studio_ports::blobs::BlobStore;

pub use crate::config::{KaggleConfig, Settings, SettingsError};
pub use crate::ports::{
    DatasetShelf, FolderError, Kept, LabNotebook, NewDataset, NoLibrary, NoNotebooks,
    NotebookFolders, Opened, Room, ShelfError,
};

use crate::account::Desk;
use crate::imports::ImportJob;
use crate::runs::PullJob;

pub const USE: Permission = Permission::new("kaggle.use");
pub const GPU: Permission = Permission::new("kaggle.gpu");

pub const PERMISSIONS: &[Permission] = &[USE, GPU];

pub const IMPORT: PolicyField = PolicyField::flag(
    "kaggle.import",
    "People can import datasets from Kaggle",
    "When this is off, nobody can search Kaggle or start an import. Datasets already imported stay in the library.",
    true,
);

const RUN_BODY_LIMIT: usize = 24 * 1_024 * 1_024;

pub struct Kaggle {
    desk: Arc<Desk>,
}

impl Kaggle {
    pub fn new(
        settings: Settings,
        secrets: Arc<dyn SecretSource>,
        shelf: Arc<dyn DatasetShelf>,
        folders: Arc<dyn NotebookFolders>,
        files: Arc<dyn BlobStore>,
    ) -> Result<Self, reqwest::Error> {
        Ok(Self {
            desk: Arc::new(Desk {
                kaggle: api::Kaggle::new(settings.api.clone())?,
                settings,
                secrets,
                shelf,
                folders,
                files,
            }),
        })
    }
}

impl Plugin for Kaggle {
    fn id(&self) -> &'static str {
        "kaggle"
    }

    fn title(&self) -> &'static str {
        "Kaggle"
    }

    fn summary(&self) -> &'static str {
        "People connect their own Kaggle account, import Kaggle datasets into the dataset library, and run notebooks on their own free Kaggle GPU."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn policies(&self) -> &'static [PolicyField] {
        &[IMPORT]
    }

    fn routes(&self) -> Routes {
        let desk = Extension(Arc::clone(&self.desk));
        Routes::new()
            .route(
                "/account",
                USE,
                get(http::account)
                    .put(http::connect)
                    .delete(http::disconnect)
                    .layer(desk.clone()),
            )
            .route("/datasets", USE, get(http::search).layer(desk.clone()))
            .route(
                "/imports",
                USE,
                get(http::imports)
                    .post(http::start_import)
                    .layer(desk.clone()),
            )
            .route(
                "/runs",
                GPU,
                get(http::runs)
                    .post(http::start_run.layer(DefaultBodyLimit::max(RUN_BODY_LIMIT)))
                    .layer(desk.clone()),
            )
            .route("/runs/{id}", GPU, get(http::run).layer(desk.clone()))
            .route(
                "/runs/{id}/output",
                GPU,
                get(http::outputs).post(http::pull).layer(desk.clone()),
            )
            .route(
                "/runs/{id}/output/{*path}",
                GPU,
                get(http::output_file).layer(desk),
            )
    }

    fn jobs(&self) -> Vec<JobHandler> {
        let imports = Arc::clone(&self.desk);
        let pulls = Arc::clone(&self.desk);
        vec![
            JobHandler::new(move |job: ImportJob, state| {
                let desk = Arc::clone(&imports);
                async move { imports::run_import(&state, &desk, job.import).await }
            }),
            JobHandler::new(move |job: PullJob, state| {
                let desk = Arc::clone(&pulls);
                async move { runs::run_pull(&state, &desk, job.run).await }
            }),
        ]
    }
}
