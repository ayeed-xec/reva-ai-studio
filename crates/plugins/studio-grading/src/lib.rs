#![forbid(unsafe_code)]

mod docker;
mod domain;
mod error;
mod export;
mod http;
mod jobs;
mod service;
mod store;

use std::convert::Infallible;
use std::sync::Arc;

use axum::Extension;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post, put};
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, Routes};
use studio_ports::blobs::BlobStore;
use studio_ports::grading::GradingRunner;

pub use docker::DockerRunner;

use crate::http::{LONGEST_NOTEBOOK, review, student};

pub const SUBMIT: Permission = Permission::new("grading.submit");
pub const REVIEW: Permission = Permission::new("grading.review");

pub struct GradingPorts {
    blobs: Arc<dyn BlobStore>,
    runner: Arc<dyn GradingRunner>,
}

pub struct Grading {
    ports: Arc<GradingPorts>,
}

impl Grading {
    pub fn new(blobs: Arc<dyn BlobStore>, runner: Arc<dyn GradingRunner>) -> Self {
        Self {
            ports: Arc::new(GradingPorts { blobs, runner }),
        }
    }
}

impl Plugin for Grading {
    fn id(&self) -> &'static str {
        "grading"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[SUBMIT, REVIEW]
    }

    fn routes(&self) -> Routes {
        let ports = Extension(Arc::clone(&self.ports));
        Routes::new()
            .route("/my/assignments", SUBMIT, get(student::assignments))
            .route(
                "/my/assignments/{assignment}",
                SUBMIT,
                get(student::assignment),
            )
            .route(
                "/my/assignments/{assignment}/submissions",
                SUBMIT,
                post(student::submit)
                    .layer::<_, Infallible>(DefaultBodyLimit::max(LONGEST_NOTEBOOK))
                    .layer(ports.clone()),
            )
            .route(
                "/my/submissions/{submission}/executed",
                SUBMIT,
                get(student::executed).layer(ports.clone()),
            )
            .route("/assignments", REVIEW, get(review::assignments))
            .route(
                "/assignments/{assignment}",
                REVIEW,
                put(review::set_up).layer(ports.clone()),
            )
            .route(
                "/assignments/{assignment}/submissions",
                REVIEW,
                get(review::submissions),
            )
            .route(
                "/assignments/{assignment}/release",
                REVIEW,
                post(review::release),
            )
            .route(
                "/assignments/{assignment}/grades.csv",
                REVIEW,
                get(review::grades),
            )
            .route("/submissions/{submission}", REVIEW, get(review::submission))
            .route(
                "/submissions/{submission}/override",
                REVIEW,
                post(review::adjust),
            )
            .route(
                "/submissions/{submission}/executed",
                REVIEW,
                get(review::executed).layer(ports),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Learn",
                label: "Grades",
                path: "/grading",
                permission: SUBMIT,
            },
            NavEntry {
                section: "Evaluation",
                label: "Notebook grading",
                path: "/grading/review",
                permission: REVIEW,
            },
        ]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        jobs::handlers(&self.ports)
    }
}
