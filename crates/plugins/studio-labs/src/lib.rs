#![forbid(unsafe_code)]

mod access;
mod authoring;
mod builder_http;
mod bundle;
mod capacity;
mod directory;
mod domain;
mod drafting;
mod error;
mod experiments;
mod http;
mod learning;
mod library;
mod live;
mod live_http;
mod progress;
mod publishing;
mod revisions;
mod service;
mod store;
mod team;

use std::convert::Infallible;
use std::sync::Arc;

use axum::Extension;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::routing::{get, post, put};
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, Routes};
use studio_ports::blobs::BlobStore;
use studio_ports::datasets::DatasetImports;
use studio_ports::grading::GradingRunner;
use studio_ports::inference::InferenceBackend;
use studio_ports::live_class::{ModelUse, WorkProgress};
use studio_ports::planning::SeatPlanner;
use studio_ports::roster::Roster;
use studio_ports::submissions::Submissions;

pub use access::LabStandings;
pub use directory::DirectoryBlobStore;

pub const OPEN: Permission = Permission::new("labs.open");
pub const AUTHOR: Permission = Permission::new("labs.author");
pub const PUBLISH: Permission = Permission::new("labs.publish");
pub const CREATE: Permission = Permission::new("labs.create");
pub const MANAGE_TEAM: Permission = Permission::new("labs.manage_team");
pub const BROWSE_LIBRARY: Permission = Permission::new("labs.browse_library");
pub const MANAGE_LIBRARY: Permission = Permission::new("labs.manage_library");
pub const EDIT_LIBRARY: Permission = Permission::new("labs.edit_library");

pub const MAX_FILE_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_BUNDLE_BYTES: usize = 100 * 1024 * 1024;

pub struct Labs {
    files: Arc<dyn BlobStore>,
    roster: Arc<dyn Roster>,
    submissions: Arc<dyn Submissions>,
    work: Arc<dyn WorkProgress>,
    model: Arc<dyn ModelUse>,
    grader: library::trial::Grader,
    imports: Option<Arc<dyn DatasetImports>>,
    drafter: drafting::Drafter,
    seats: experiments::Seats,
}

impl Labs {
    pub fn new(
        files: Arc<dyn BlobStore>,
        roster: Arc<dyn Roster>,
        submissions: Arc<dyn Submissions>,
        work: Arc<dyn WorkProgress>,
        model: Arc<dyn ModelUse>,
    ) -> Self {
        Self {
            files,
            roster,
            submissions,
            work,
            model,
            grader: None,
            imports: None,
            drafter: None,
            seats: None,
        }
    }

    #[must_use]
    pub fn grading_trials_with(mut self, grader: Option<Arc<dyn GradingRunner>>) -> Self {
        self.grader = grader;
        self
    }

    #[must_use]
    pub fn planning_seats_with(mut self, seats: Arc<dyn SeatPlanner>) -> Self {
        self.seats = Some(seats);
        self
    }

    #[must_use]
    pub fn drafting_with(mut self, inference: Arc<dyn InferenceBackend>) -> Self {
        self.drafter = Some(inference);
        self
    }

    #[must_use]
    pub fn importing_datasets_with(mut self, imports: Arc<dyn DatasetImports>) -> Self {
        self.imports = Some(imports);
        self
    }
}

impl Labs {
    fn builder_extensions(&self) -> (Extension<drafting::Drafter>, Extension<experiments::Seats>) {
        (
            Extension(self.drafter.clone()),
            Extension(self.seats.clone()),
        )
    }
}

impl Plugin for Labs {
    fn id(&self) -> &'static str {
        "labs"
    }

    fn title(&self) -> &'static str {
        "Labs"
    }

    fn summary(&self) -> &'static str {
        "Faculty build labs and publish them to their batches."
    }

    fn permissions(&self) -> &'static [Permission] {
        &[
            OPEN,
            AUTHOR,
            PUBLISH,
            CREATE,
            MANAGE_TEAM,
            BROWSE_LIBRARY,
            MANAGE_LIBRARY,
            EDIT_LIBRARY,
        ]
    }

    fn scoped_permissions(&self) -> &'static [Permission] {
        &[AUTHOR, PUBLISH, MANAGE_TEAM]
    }

    fn routes(&self) -> Routes {
        let files = Extension(Arc::clone(&self.files));
        let roster = Extension(Arc::clone(&self.roster));
        let submissions = Extension(Arc::clone(&self.submissions));
        let work = Extension(Arc::clone(&self.work));
        let model = Extension(Arc::clone(&self.model));
        let routes = Routes::new()
            .route(
                "/labs",
                CREATE,
                get(authoring::list)
                    .post(authoring::create)
                    .layer::<_, Infallible>(roster.clone())
                    .layer(submissions.clone()),
            )
            .route(
                "/labs/{lab}",
                PUBLISH,
                get(authoring::detail).layer(files.clone()),
            )
            .route(
                "/labs/{lab}/team/{person}",
                PUBLISH,
                put(team::join).delete(team::leave),
            )
            .route(
                "/labs/{lab}/versions",
                PUBLISH,
                post(authoring::start_version).layer(files.clone()),
            )
            .route(
                "/labs/{lab}/versions/{version}/manifest",
                PUBLISH,
                put(authoring::edit_manifest),
            )
            .route(
                "/labs/{lab}/versions/{version}/files/{name}",
                PUBLISH,
                get(authoring::fetch)
                    .put(authoring::upload.layer(DefaultBodyLimit::max(MAX_FILE_BYTES)))
                    .delete(authoring::remove)
                    .layer(files.clone()),
            )
            .route(
                "/labs/{lab}/versions/{version}/capacity",
                PUBLISH,
                get(publishing::capacity),
            )
            .route(
                "/labs/{lab}/versions/{version}/assignments",
                PUBLISH,
                post(publishing::publish).layer(files.clone()),
            )
            .route(
                "/class-slots",
                PUBLISH,
                get(publishing::class_slots).post(publishing::add_class_slot),
            )
            .route(
                "/class-slots/{slot}/live",
                PUBLISH,
                get(live_http::live_class)
                    .layer::<_, Infallible>(roster.clone())
                    .layer::<_, Infallible>(work)
                    .layer::<_, Infallible>(model.clone()),
            )
            .route(
                "/class-slots/{slot}/answer-length",
                PUBLISH,
                put(live_http::set_answer_length)
                    .delete(live_http::restore_answer_length)
                    .layer::<_, Infallible>(model),
            )
            .route(
                "/assigned",
                OPEN,
                get(learning::list)
                    .layer::<_, Infallible>(roster.clone())
                    .layer(submissions.clone()),
            )
            .route(
                "/assigned/{assignment}",
                OPEN,
                get(learning::page)
                    .layer::<_, Infallible>(files.clone())
                    .layer::<_, Infallible>(roster.clone())
                    .layer(submissions),
            )
            .route(
                "/assigned/{assignment}/files/{name}",
                OPEN,
                get(learning::fetch)
                    .layer::<_, Infallible>(files.clone())
                    .layer(roster),
            );
        let routes = builder_routes(routes, files.clone(), self.builder_extensions());
        let routes = library_routes(routes, files);
        match &self.imports {
            Some(imports) => dataset_routes(routes, Extension(Arc::clone(imports))),
            None => routes,
        }
    }

    fn jobs(&self) -> Vec<JobHandler> {
        library::trial::handlers(&self.files, &self.grader)
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Learn",
                label: "My labs",
                path: "/labs",
                permission: OPEN,
            },
            NavEntry {
                section: "Teaching",
                label: "Labs",
                path: "/teaching/labs",
                permission: CREATE,
            },
            NavEntry {
                section: "Teaching",
                label: "Lab library",
                path: "/teaching/library",
                permission: BROWSE_LIBRARY,
            },
            NavEntry {
                section: "Administration",
                label: "Lab library",
                path: "/admin/library",
                permission: MANAGE_LIBRARY,
            },
        ]
    }
}

fn dataset_routes(routes: Routes, imports: Extension<Arc<dyn DatasetImports>>) -> Routes {
    routes
        .route(
            "/library/labs/{id}/versions/{version}/datasets",
            MANAGE_LIBRARY,
            post(library::datasets::add_for_lab).layer(imports.clone()),
        )
        .route(
            "/library/datasets",
            MANAGE_LIBRARY,
            post(library::datasets::add_for_library).layer(imports),
        )
}

fn builder_routes(
    routes: Routes,
    files: Extension<Arc<dyn BlobStore>>,
    (drafting, seats): (Extension<drafting::Drafter>, Extension<experiments::Seats>),
) -> Routes {
    routes
        .route(
            "/labs/{lab}/versions/{version}/experiments",
            PUBLISH,
            get(builder_http::list)
                .post(builder_http::add)
                .layer(seats.clone()),
        )
        .route(
            "/labs/{lab}/versions/{version}/experiments/{experiment}",
            PUBLISH,
            put(builder_http::edit)
                .delete(builder_http::remove)
                .layer(seats),
        )
        .route(
            "/labs/{lab}/versions/{version}/experiments/{experiment}/solution",
            PUBLISH,
            get(builder_http::fetch_solution)
                .put(builder_http::upload_solution.layer(DefaultBodyLimit::max(MAX_FILE_BYTES)))
                .layer(files.clone()),
        )
        .route(
            "/labs/{lab}/versions/{version}/experiments/{experiment}/checks",
            PUBLISH,
            get(builder_http::fetch_checks)
                .put(builder_http::upload_checks.layer(DefaultBodyLimit::max(MAX_FILE_BYTES)))
                .layer(files.clone()),
        )
        .route(
            "/labs/{lab}/versions/{version}/experiments/{experiment}/draft",
            PUBLISH,
            get(builder_http::review_draft)
                .post(builder_http::draft.layer(drafting))
                .put(builder_http::decide_draft)
                .layer(files.clone()),
        )
        .route(
            "/labs/{lab}/versions/{version}/copies",
            PUBLISH,
            post(builder_http::copy).layer(files.clone()),
        )
        .route(
            "/labs/{lab}/versions/{version}/corrections",
            PUBLISH,
            post(builder_http::correct).layer(files),
        )
}

fn library_routes(routes: Routes, files: Extension<Arc<dyn BlobStore>>) -> Routes {
    routes
        .route("/library/labs", BROWSE_LIBRARY, get(library::http::list))
        .route(
            "/library/labs/{id}/versions/{version}",
            BROWSE_LIBRARY,
            get(library::http::preview).layer(files.clone()),
        )
        .route(
            "/library/labs/{id}/versions/{version}/use",
            BROWSE_LIBRARY,
            post(library::http::use_lab).layer(files.clone()),
        )
        .route(
            "/library/labs/{id}/versions",
            EDIT_LIBRARY,
            post(library::http::edit.layer(DefaultBodyLimit::max(3 * MAX_FILE_BYTES)))
                .layer(files.clone()),
        )
        .route(
            "/library/labs/{id}/versions/{version}/restore",
            EDIT_LIBRARY,
            post(library::http::restore).layer(files.clone()),
        )
        .route(
            "/library/labs/{id}/versions/{version}/trials",
            EDIT_LIBRARY,
            post(library::trial::start_library).layer(files.clone()),
        )
        .route(
            "/library/labs/{id}/trials/{trial}",
            EDIT_LIBRARY,
            get(library::trial::library_trial),
        )
        .route(
            "/labs/{lab}/versions/{version}/trials",
            PUBLISH,
            post(library::trial::start_lab).layer(files.clone()),
        )
        .route(
            "/labs/{lab}/versions/{version}/trials/{trial}",
            PUBLISH,
            get(library::trial::lab_trial),
        )
        .route(
            "/library/labs/{id}/history",
            BROWSE_LIBRARY,
            get(library::http::history).layer(files.clone()),
        )
        .route(
            "/library/labs/{id}/compare",
            BROWSE_LIBRARY,
            get(library::http::compare),
        )
        .route(
            "/library/labs/{id}/hidden",
            MANAGE_LIBRARY,
            put(library::http::hide),
        )
        .route(
            "/library/bundles",
            MANAGE_LIBRARY,
            get(library::http::uploads)
                .post(library::http::upload.layer(DefaultBodyLimit::max(MAX_BUNDLE_BYTES)))
                .layer(files),
        )
}
