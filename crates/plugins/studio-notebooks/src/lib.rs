#![forbid(unsafe_code)]

mod error;
mod http;
mod hub;
mod lite;
mod paths;
mod proxy;
mod shelf;

use std::path::PathBuf;
use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, on, post};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};
use studio_ports::blobs::BlobStore;
use time::OffsetDateTime;
use uuid::Uuid;

pub use hub::HubConnection;
pub use shelf::{LabCode, LabNotebook, LabShelf, RunsOn, ShelfError, StockedShelf};

use crate::error::NotebookError;
use crate::hub::Hub;

pub const OPEN: Permission = Permission::new("notebooks.open");

pub struct Notebooks {
    shared: Arc<Shared>,
}

pub(crate) struct Shared {
    shelf: Arc<dyn LabShelf>,
    files: Arc<dyn BlobStore>,
    browser: PathBuf,
    hub: Option<Hub>,
}

impl Shared {
    async fn notebook(&self, lab: Uuid, now: OffsetDateTime) -> Result<LabNotebook, NotebookError> {
        self.shelf
            .open_lab(lab, now)
            .await?
            .ok_or(NotebookError::LabNotFound)
    }
}

impl Notebooks {
    pub fn new(
        shelf: Arc<dyn LabShelf>,
        files: Arc<dyn BlobStore>,
        browser_assets: PathBuf,
        hub: Option<HubConnection>,
    ) -> Result<Self, reqwest::Error> {
        Ok(Self {
            shared: Arc::new(Shared {
                shelf,
                files,
                browser: browser_assets,
                hub: hub.map(Hub::new).transpose()?,
            }),
        })
    }
}

impl Plugin for Notebooks {
    fn id(&self) -> &'static str {
        "notebooks"
    }

    fn title(&self) -> &'static str {
        "Notebooks"
    }

    fn summary(&self) -> &'static str {
        "Opens a notebook for each lab, in the browser or on the cluster."
    }

    fn permissions(&self) -> &'static [Permission] {
        &[OPEN]
    }

    fn routes(&self) -> Routes {
        let shared = Extension(Arc::clone(&self.shared));
        Routes::new()
            .route("/labs/{lab}", OPEN, get(http::page).layer(shared.clone()))
            .route(
                "/labs/{lab}/start",
                OPEN,
                post(http::start).layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/stop",
                OPEN,
                post(http::stop).layer(shared.clone()),
            )
            .route(
                "/lite/{lab}/{*path}",
                OPEN,
                get(lite::serve).layer(shared.clone()),
            )
            .route(
                "/jupyter/{*path}",
                OPEN,
                on(proxy::METHODS, proxy::forward).layer(shared),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[NavEntry {
            section: "Learn",
            label: "Notebooks",
            path: "/notebooks",
            permission: OPEN,
        }]
    }
}
