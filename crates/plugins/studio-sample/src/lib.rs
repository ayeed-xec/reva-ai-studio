#![forbid(unsafe_code)]

mod http;

use axum::routing::{get, post};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};

pub const READ: Permission = Permission::new("sample.read");
pub const SIGNAL: Permission = Permission::new("sample.signal");

pub struct Sample;

impl Plugin for Sample {
    fn id(&self) -> &'static str {
        "sample"
    }

    fn title(&self) -> &'static str {
        "Sample"
    }

    fn summary(&self) -> &'static str {
        "A feature used only to test the studio."
    }

    fn permissions(&self) -> &'static [Permission] {
        &[READ, SIGNAL]
    }

    fn routes(&self) -> Routes {
        Routes::new()
            .route("/caller", READ, get(http::caller))
            .route("/signals", SIGNAL, post(http::signal))
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[NavEntry {
            section: "Samples",
            label: "Sample",
            path: "/sample",
            permission: READ,
        }]
    }
}
