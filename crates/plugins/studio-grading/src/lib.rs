#![forbid(unsafe_code)]

mod checks;
mod docker;
mod domain;
mod error;
mod export;
mod extensions;
mod feedback;
mod http;
mod jobs;
mod learning;
mod progress;
mod remote;
mod service;
mod standings;
mod store;

use std::convert::Infallible;
use std::sync::Arc;

use axum::Extension;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post, put};
use studio_plugin::events::teaching::LabPublished;
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, PluginState, Routes, Subscription};
use studio_ports::blobs::BlobStore;
use studio_ports::grading::GradingRunner;
use studio_ports::roster::Roster;

pub use docker::DockerRunner;
pub use progress::SubmissionRecords;
pub use remote::RemoteRunner;
pub use standings::SubmissionStandings;

use crate::http::{LONGEST_NOTEBOOK, review, student};

pub const SUBMIT: Permission = Permission::new("grading.submit");
pub const REVIEW: Permission = Permission::new("grading.review");
pub const RELEASE: Permission = Permission::new("grading.release");
pub const EXTEND: Permission = Permission::new("grading.extend");

pub const PERMISSIONS: &[Permission] = &[SUBMIT, REVIEW, RELEASE, EXTEND];

pub struct GradingPorts {
    blobs: Arc<dyn BlobStore>,
    runner: Arc<dyn GradingRunner>,
    roster: Arc<dyn Roster>,
}

pub struct Grading {
    ports: Arc<GradingPorts>,
}

impl Grading {
    pub fn new(
        blobs: Arc<dyn BlobStore>,
        runner: Arc<dyn GradingRunner>,
        roster: Arc<dyn Roster>,
    ) -> Self {
        Self {
            ports: Arc::new(GradingPorts {
                blobs,
                runner,
                roster,
            }),
        }
    }
}

impl Plugin for Grading {
    fn id(&self) -> &'static str {
        "grading"
    }

    fn title(&self) -> &'static str {
        "Grading"
    }

    fn summary(&self) -> &'static str {
        "Marks lab submissions and lets faculty review and release grades."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn scoped_permissions(&self) -> &'static [Permission] {
        &[REVIEW, RELEASE, EXTEND]
    }

    fn routes(&self) -> Routes {
        let ports = Extension(Arc::clone(&self.ports));
        Routes::new()
            .route(
                "/my/assignments",
                SUBMIT,
                get(student::assignments).layer(ports.clone()),
            )
            .route(
                "/my/assignments/{assignment}",
                SUBMIT,
                get(student::assignment).layer(ports.clone()),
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
            .route(
                "/assignments",
                REVIEW,
                get(review::assignments).layer(ports.clone()),
            )
            .route(
                "/assignments/{assignment}",
                RELEASE,
                put(review::change_settings).layer(ports.clone()),
            )
            .route(
                "/assignments/{assignment}/submissions",
                REVIEW,
                get(review::submissions).layer(ports.clone()),
            )
            .route(
                "/assignments/{assignment}/release",
                RELEASE,
                post(review::release).layer(ports.clone()),
            )
            .route(
                "/assignments/{assignment}/extensions/{student}",
                EXTEND,
                put(review::extend).layer(ports.clone()),
            )
            .route(
                "/assignments/{assignment}/grades.csv",
                REVIEW,
                get(review::grades).layer(ports.clone()),
            )
            .route(
                "/batches/{batch}/grades.csv",
                REVIEW,
                get(review::batch_grades).layer(ports.clone()),
            )
            .route(
                "/submissions/{submission}",
                REVIEW,
                get(review::submission).layer(ports.clone()),
            )
            .route(
                "/submissions/{submission}/override",
                REVIEW,
                post(review::adjust).layer(ports.clone()),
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
                section: "Teaching",
                label: "Grading",
                path: "/grading/review",
                permission: REVIEW,
            },
        ]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        jobs::handlers(&self.ports)
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        let ports = Arc::clone(&self.ports);
        vec![Subscription::new(
            "grading.set_up_published_lab",
            move |published: LabPublished, state: PluginState| {
                let ports = Arc::clone(&ports);
                async move { service::set_up(&state, &ports, published.into()).await }
            },
        )]
    }
}
