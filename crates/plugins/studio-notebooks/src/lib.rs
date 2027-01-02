#![forbid(unsafe_code)]

mod error;
mod folders;
mod http;
mod hub;
mod lite;
mod paths;
mod proxy;
mod reaper;
mod runtime;
mod seat;
mod sections;
mod shelf;
mod versions;
mod working;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use axum::Extension;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::routing::{get, on, post};
use studio_plugin::events::{AccountDisabled, NotebookSubmitted};
use studio_plugin::{
    Caller, Clock, JobHandler, NavEntry, Permission, Plugin, PluginState, PolicyField, Routes,
    Scope, Subscription,
};
use studio_ports::blobs::BlobStore;
use studio_ports::datasets::DatasetLibrary;
use studio_ports::roster::{PersonId, Roster};
use studio_ports::seats::{NoSeats, Seats};
use time::OffsetDateTime;
use uuid::Uuid;

pub use folders::{LabFolderError, LabFolders, LabWork};
pub use hub::HubConnection;
pub use lite::BROWSER_DATASETS;
pub use runtime::STUDENT_GPU_MINUTES;
pub use seat::EXECUTION_TIMEOUT_MINUTES;
pub use sections::Section;
pub use shelf::{
    ClassGpu, GpuShare, LabBrief, LabCode, LabNotebook, LabPlan, LabShelf, PlannedSection, RunsOn,
    ShelfError, StockedShelf,
};

use crate::error::NotebookError;
use crate::hub::Hub;
use crate::lite::{file_names, is_notebook};

pub const OPEN: Permission = Permission::new("notebooks.open");
const LEARN: Permission = Permission::new("labs.open");
pub const VIEW_STUDENT_VERSIONS: Permission = Permission::new("notebooks.view_student_versions");

pub const PERMISSIONS: &[Permission] = &[OPEN, VIEW_STUDENT_VERSIONS];

pub struct Notebooks {
    shared: Arc<Shared>,
}

pub(crate) struct Shared {
    shelf: Arc<dyn LabShelf>,
    files: Arc<dyn BlobStore>,
    roster: Arc<dyn Roster>,
    browser: PathBuf,
    hub: Option<Hub>,
    datasets: Arc<dyn DatasetLibrary>,
    seated: OnceLock<Arc<dyn Seats>>,
}

impl Shared {
    fn seats(&self) -> Arc<dyn Seats> {
        self.seated
            .get()
            .map_or_else(|| Arc::new(NoSeats) as Arc<dyn Seats>, Arc::clone)
    }

    fn turns_required(&self) -> bool {
        self.seated.get().is_some()
    }

    async fn notebook(&self, lab: Uuid, now: OffsetDateTime) -> Result<LabNotebook, NotebookError> {
        self.shelf
            .open_lab(lab, now)
            .await?
            .ok_or(NotebookError::LabNotFound)
    }

    async fn notebook_of(
        &self,
        person: Uuid,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<LabNotebook, NotebookError> {
        let batches: Vec<Uuid> = self
            .roster
            .batches_of(PersonId::from_uuid(person))
            .await?
            .iter()
            .map(|batch| batch.as_uuid())
            .collect();
        self.shelf
            .open_lab_for(lab, &batches, now)
            .await?
            .ok_or(NotebookError::LabNotFound)
    }

    async fn notebook_for(
        &self,
        caller: &Caller,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<LabNotebook, NotebookError> {
        if caller.holds(LEARN) {
            let taking = self.shelf.batches_taking(lab).await?;
            let person = PersonId::from_uuid(caller.user().as_uuid());
            let theirs = self.roster.batches_of(person).await?;
            if !taking.is_empty()
                && !theirs.iter().any(|batch| taking.contains(&batch.as_uuid()))
                && !taking
                    .iter()
                    .any(|&batch| caller.holds_on(VIEW_STUDENT_VERSIONS, Scope::Batch(batch)))
            {
                return Err(NotebookError::LabNotFound);
            }
        }
        self.notebook_of(caller.user().as_uuid(), lab, now).await
    }

    fn server_for(&self, notebook: &LabNotebook) -> Option<&Hub> {
        match (notebook.runs_on, self.hub.as_ref()) {
            (RunsOn::Server { .. }, Some(hub)) => Some(hub),
            _ => None,
        }
    }

    async fn notebook_file(&self, notebook: &LabNotebook) -> Result<String, NotebookError> {
        file_names(self.files.as_ref(), &notebook.files)
            .await?
            .into_iter()
            .find(|name| is_notebook(name))
            .ok_or(NotebookError::NoNotebookFile)
    }
}

pub(crate) fn lab_folder(notebook: &LabNotebook) -> &str {
    notebook
        .files
        .as_str()
        .rsplit_once('/')
        .map_or("", |(folder, _)| folder)
}

impl Notebooks {
    pub fn new(
        shelf: Arc<dyn LabShelf>,
        files: Arc<dyn BlobStore>,
        roster: Arc<dyn Roster>,
        browser_assets: PathBuf,
        hub: Option<HubConnection>,
        datasets: Arc<dyn DatasetLibrary>,
    ) -> Result<Self, reqwest::Error> {
        Ok(Self {
            shared: Arc::new(Shared {
                shelf,
                files,
                roster,
                browser: browser_assets,
                hub: hub.map(Hub::new).transpose()?,
                datasets,
                seated: OnceLock::new(),
            }),
        })
    }

    #[must_use]
    pub fn seating_with(self, seats: Arc<dyn Seats>) -> Self {
        if self.shared.seated.set(seats).is_err() {
            tracing::warn!("notebook seats were wired twice; the first wiring stays");
        }
        self
    }
}

impl Notebooks {
    pub fn folders(&self, clock: Arc<dyn Clock>) -> LabFolders {
        LabFolders::new(Arc::clone(&self.shared), clock)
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
        PERMISSIONS
    }

    fn policies(&self) -> &[PolicyField] {
        &[
            BROWSER_DATASETS,
            STUDENT_GPU_MINUTES,
            EXECUTION_TIMEOUT_MINUTES,
        ]
    }

    fn scoped_permissions(&self) -> &'static [Permission] {
        &[VIEW_STUDENT_VERSIONS]
    }

    fn routes(&self) -> Routes {
        let shared = Extension(Arc::clone(&self.shared));
        Routes::new()
            .route(
                "/mine",
                OPEN,
                get(versions::http::mine).layer(shared.clone()),
            )
            .route("/labs/{lab}", OPEN, get(http::page).layer(shared.clone()))
            .route(
                "/labs/{lab}/start",
                OPEN,
                post(http::start).layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/seat",
                OPEN,
                post(seat::seat).layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/seat/give-back",
                OPEN,
                post(seat::give_back).layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/seat/wait",
                OPEN,
                post(seat::wait).layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/stop",
                OPEN,
                post(http::stop.layer(DefaultBodyLimit::max(versions::BODY_LIMIT)))
                    .layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/versions",
                OPEN,
                get(versions::http::list)
                    .post(versions::http::save.layer(DefaultBodyLimit::max(versions::BODY_LIMIT)))
                    .layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/versions/compare",
                OPEN,
                get(versions::http::compare).layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/versions/{version}",
                OPEN,
                get(versions::http::view).layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/versions/{version}/restore",
                OPEN,
                post(versions::http::restore.layer(DefaultBodyLimit::max(versions::BODY_LIMIT)))
                    .layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/solution",
                VIEW_STUDENT_VERSIONS,
                get(versions::http::solution).layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/students/{student}/versions",
                VIEW_STUDENT_VERSIONS,
                get(versions::http::student_list).layer(shared.clone()),
            )
            .route(
                "/labs/{lab}/students/{student}/versions/{version}",
                VIEW_STUDENT_VERSIONS,
                get(versions::http::student_view).layer(shared.clone()),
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
        &[
            NavEntry {
                section: "Learn",
                label: "Notebooks",
                path: "/notebooks",
                permission: OPEN,
            },
            NavEntry {
                section: "Teaching",
                label: "Student notebooks",
                path: "/notebooks/students",
                permission: VIEW_STUDENT_VERSIONS,
            },
        ]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        let shared = Arc::clone(&self.shared);
        vec![
            JobHandler::new(move |job: StopDisabled, state: PluginState| {
                let shared = Arc::clone(&shared);
                async move { http::stop_for_disabled(&shared, &state, job.0.user).await }
            }),
            reaper::handler(Arc::clone(&self.shared)),
        ]
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        let shared = Arc::clone(&self.shared);
        let stopping = Arc::clone(&self.shared);
        vec![
            Subscription::new(
                "notebooks.keep_submitted_version",
                move |submitted: NotebookSubmitted, state: PluginState| {
                    let shared = Arc::clone(&shared);
                    async move { versions::keep_submitted(&shared, &state, submitted).await }
                },
            ),
            Subscription::new(
                "notebooks.stop_disabled_account",
                move |disabled: AccountDisabled, state: PluginState| {
                    let shared = Arc::clone(&stopping);
                    async move { http::stop_for_disabled(&shared, &state, disabled.user).await }
                },
            ),
        ]
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(crate) struct StopDisabled(pub(crate) studio_plugin::events::DisabledAccountJob);

impl studio_plugin::Job for StopDisabled {
    const KIND: &'static str = studio_plugin::events::STOP_NOTEBOOKS_JOB;
    const MAX_ATTEMPTS: std::num::NonZeroU32 = std::num::NonZeroU32::MIN.saturating_add(19);
}
