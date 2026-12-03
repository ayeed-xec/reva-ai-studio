#![forbid(unsafe_code)]

mod access;
mod authoring;
mod bundle;
mod capacity;
mod directory;
mod domain;
mod error;
mod http;
mod learning;
mod live;
mod live_http;
mod publishing;
mod service;
mod store;
mod team;

use std::convert::Infallible;
use std::sync::Arc;

use axum::Extension;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::routing::{get, post, put};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};
use studio_ports::blobs::BlobStore;
use studio_ports::live_class::{ModelUse, WorkProgress};
use studio_ports::roster::Roster;

pub use access::LabStandings;
pub use directory::DirectoryBlobStore;

pub const OPEN: Permission = Permission::new("labs.open");
pub const AUTHOR: Permission = Permission::new("labs.author");
pub const PUBLISH: Permission = Permission::new("labs.publish");
pub const CREATE: Permission = Permission::new("labs.create");
pub const MANAGE_TEAM: Permission = Permission::new("labs.manage_team");

pub const MAX_FILE_BYTES: usize = 25 * 1024 * 1024;

pub struct Labs {
    files: Arc<dyn BlobStore>,
    roster: Arc<dyn Roster>,
    work: Arc<dyn WorkProgress>,
    model: Arc<dyn ModelUse>,
}

impl Labs {
    pub fn new(
        files: Arc<dyn BlobStore>,
        roster: Arc<dyn Roster>,
        work: Arc<dyn WorkProgress>,
        model: Arc<dyn ModelUse>,
    ) -> Self {
        Self {
            files,
            roster,
            work,
            model,
        }
    }
}

impl Plugin for Labs {
    fn id(&self) -> &'static str {
        "labs"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[OPEN, AUTHOR, PUBLISH, CREATE, MANAGE_TEAM]
    }

    fn scoped_permissions(&self) -> &'static [Permission] {
        &[AUTHOR, PUBLISH, MANAGE_TEAM]
    }

    fn routes(&self) -> Routes {
        let files = Extension(Arc::clone(&self.files));
        let roster = Extension(Arc::clone(&self.roster));
        let work = Extension(Arc::clone(&self.work));
        let model = Extension(Arc::clone(&self.model));
        Routes::new()
            .route(
                "/labs",
                CREATE,
                get(authoring::list).post(authoring::create),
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
            .route("/assigned", OPEN, get(learning::list).layer(roster.clone()))
            .route(
                "/assigned/{assignment}",
                OPEN,
                get(learning::page)
                    .layer::<_, Infallible>(files.clone())
                    .layer(roster.clone()),
            )
            .route(
                "/assigned/{assignment}/files/{name}",
                OPEN,
                get(learning::fetch)
                    .layer::<_, Infallible>(files)
                    .layer(roster),
            )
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
        ]
    }
}
