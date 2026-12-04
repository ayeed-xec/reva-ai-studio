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
use studio_plugin::{
    JobHandler, Permission, Persona, Plugin, Policy, PolicyField, PolicyOption, Routes,
};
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

pub const IMPORT: PolicyField = PolicyField::flag(
    "kaggle.import",
    "People can import datasets from Kaggle",
    "When this is off, nobody can search Kaggle or start an import. Datasets already imported stay in the library.",
    true,
);

const BOTH: &str = "both";
const RESEARCHERS: &str = "researchers";
const STUDENTS: &str = "students";
const NOBODY: &str = "nobody";

pub const GPU_RUNS: PolicyField = PolicyField::choice(
    "kaggle.gpu_runs",
    "Who can run notebooks on their own Kaggle GPU",
    "Runs use each person's own free Kaggle quota and send the notebook and its data to Kaggle, outside the college. Researchers here means researchers, faculty and admins.",
    &[
        PolicyOption {
            value: BOTH,
            label: "Researchers and students",
        },
        PolicyOption {
            value: RESEARCHERS,
            label: "Researchers only",
        },
        PolicyOption {
            value: STUDENTS,
            label: "Students only",
        },
        PolicyOption {
            value: NOBODY,
            label: "Nobody",
        },
    ],
    BOTH,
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

fn gpu_runs_for(policy: &Policy, persona: Persona) -> bool {
    let choice = policy.choice(&GPU_RUNS);
    match persona {
        Persona::Student => matches!(choice, BOTH | STUDENTS),
        Persona::Admin | Persona::Faculty | Persona::Researcher => {
            matches!(choice, BOTH | RESEARCHERS)
        }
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
        &[USE, GPU]
    }

    fn policies(&self) -> &'static [PolicyField] {
        &[IMPORT, GPU_RUNS]
    }

    fn withheld(&self, policy: &Policy, persona: Persona) -> Vec<Permission> {
        if gpu_runs_for(policy, persona) {
            Vec::new()
        } else if policy.flag(&IMPORT) {
            vec![GPU]
        } else {
            vec![GPU, USE]
        }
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
