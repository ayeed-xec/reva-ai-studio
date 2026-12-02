#![forbid(unsafe_code)]

mod authoring;
mod bundle;
mod capacity;
mod directory;
mod domain;
mod error;
mod http;
mod learning;
mod publishing;
mod service;
mod store;

use std::sync::Arc;

use axum::Extension;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::routing::{get, post, put};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};
use studio_ports::blobs::BlobStore;

pub use directory::DirectoryBlobStore;

pub const OPEN: Permission = Permission::new("labs.open");
pub const AUTHOR: Permission = Permission::new("labs.author");
pub const PUBLISH: Permission = Permission::new("labs.publish");

pub const MAX_FILE_BYTES: usize = 25 * 1024 * 1024;

pub struct Labs {
    files: Arc<dyn BlobStore>,
}

impl Labs {
    pub fn new(files: Arc<dyn BlobStore>) -> Self {
        Self { files }
    }
}

impl Plugin for Labs {
    fn id(&self) -> &'static str {
        "labs"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[OPEN, AUTHOR, PUBLISH]
    }

    fn routes(&self) -> Routes {
        let files = Extension(Arc::clone(&self.files));
        Routes::new()
            .route(
                "/labs",
                AUTHOR,
                get(authoring::list).post(authoring::create),
            )
            .route(
                "/labs/{lab}",
                AUTHOR,
                get(authoring::detail).layer(files.clone()),
            )
            .route(
                "/labs/{lab}/versions",
                AUTHOR,
                post(authoring::start_version).layer(files.clone()),
            )
            .route(
                "/labs/{lab}/versions/{version}/manifest",
                AUTHOR,
                put(authoring::edit_manifest),
            )
            .route(
                "/labs/{lab}/versions/{version}/files/{name}",
                AUTHOR,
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
            .route("/assigned", OPEN, get(learning::list))
            .route(
                "/assigned/{assignment}",
                OPEN,
                get(learning::page).layer(files.clone()),
            )
            .route(
                "/assigned/{assignment}/files/{name}",
                OPEN,
                get(learning::fetch).layer(files),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Learn",
                label: "Labs",
                path: "/labs",
                permission: OPEN,
            },
            NavEntry {
                section: "Teaching",
                label: "Lab builder",
                path: "/teaching/labs",
                permission: AUTHOR,
            },
        ]
    }
}
