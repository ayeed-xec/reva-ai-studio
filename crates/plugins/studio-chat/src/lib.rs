#![forbid(unsafe_code)]

mod attachments;
mod compaction;
mod conversations;
mod http;
mod notebook;
mod store;
mod teaching;

use std::convert::Infallible;
use std::sync::Arc;

use axum::Extension;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post, put};
use studio_plugin::{NavEntry, Permission, Plugin, PluginState, PolicyField, Routes};
use studio_ports::blobs::BlobStore;
use studio_ports::experiments::{Experiments, NoExperiments};
use studio_ports::inference::InferenceBackend;
use studio_ports::metering::ChatMeter;
use studio_ports::roster::Roster;

pub const USE: Permission = Permission::new("chat.use");

pub const PERMISSIONS: &[Permission] = &[USE];
const USE_RESEARCH_MODELS: Permission = Permission::new("gateway.use_research_models");

pub struct Chat {
    inference: Arc<dyn InferenceBackend>,
    meter: Arc<dyn ChatMeter<PluginState>>,
    roster: Arc<dyn Roster>,
    blobs: Arc<dyn BlobStore>,
    experiments: Arc<dyn Experiments>,
}

impl Chat {
    pub fn new(
        inference: Arc<dyn InferenceBackend>,
        meter: Arc<dyn ChatMeter<PluginState>>,
        roster: Arc<dyn Roster>,
        blobs: Arc<dyn BlobStore>,
    ) -> Self {
        Self {
            inference,
            meter,
            roster,
            blobs,
            experiments: Arc::new(NoExperiments),
        }
    }

    fn notebook_routes(&self, routes: Routes) -> Routes {
        let experiments = Extension(Arc::clone(&self.experiments));
        routes
            .route(
                "/notebook-ai/help",
                USE,
                get(notebook::help)
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.roster)))
                    .layer::<_, Infallible>(experiments.clone()),
            )
            .route(
                "/notebook-ai/ask",
                USE,
                post(notebook::ask)
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.inference)))
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.meter)))
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.roster)))
                    .layer::<_, Infallible>(experiments.clone()),
            )
            .route(
                "/notebook-ai/questions",
                USE,
                post(notebook::questions)
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.inference)))
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.meter)))
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.roster)))
                    .layer::<_, Infallible>(experiments.clone()),
            )
            .route(
                "/notebook-ai/answers",
                USE,
                post(notebook::save_answers)
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.roster)))
                    .layer::<_, Infallible>(experiments.clone()),
            )
            .route(
                "/notebook-ai/experiments/{experiment}/cells",
                USE,
                put(notebook::save_cells)
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.roster)))
                    .layer::<_, Infallible>(experiments.clone()),
            )
            .route(
                "/notebook-ai/experiments/{experiment}/accepted",
                USE,
                post(notebook::accepted)
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.roster)))
                    .layer::<_, Infallible>(experiments.clone()),
            )
            .route(
                "/notebook-ai/batches/{batch}/usage",
                USE,
                get(notebook::batch_usage)
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.roster)))
                    .layer::<_, Infallible>(experiments.clone()),
            )
    }

    #[must_use]
    pub fn reading_experiments(mut self, experiments: Arc<dyn Experiments>) -> Self {
        self.experiments = experiments;
        self
    }
}

impl Plugin for Chat {
    fn id(&self) -> &'static str {
        "chat"
    }

    fn title(&self) -> &'static str {
        "Chat"
    }

    fn summary(&self) -> &'static str {
        "Students and staff chat with the class model."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn policies(&self) -> &'static [PolicyField] {
        &[compaction::COMPACT_AT]
    }

    fn routes(&self) -> Routes {
        let inference = Extension(Arc::clone(&self.inference));
        let meter = Extension(Arc::clone(&self.meter));
        let routes = Routes::new()
            .route(
                "/models",
                USE,
                get(http::models)
                    .layer::<_, Infallible>(inference.clone())
                    .layer::<_, Infallible>(meter.clone()),
            )
            .route(
                "/completions",
                USE,
                post(http::complete)
                    .layer::<_, Infallible>(inference)
                    .layer::<_, Infallible>(meter)
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.roster)))
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.blobs))),
            )
            .route(
                "/attachments",
                USE,
                post(attachments::upload)
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.blobs)))
                    .layer::<_, Infallible>(DefaultBodyLimit::max(
                        studio_documents::MAX_FILE_BYTES + 1,
                    )),
            )
            .route(
                "/tutoring/batches/{batch}",
                USE,
                get(teaching::batch).put(teaching::set_batch),
            )
            .route(
                "/teaching",
                USE,
                get(teaching::mode).layer::<_, Infallible>(Extension(Arc::clone(&self.roster))),
            )
            .route(
                "/conversations",
                USE,
                get(conversations::list).post(conversations::start),
            )
            .route(
                "/conversations/{id}",
                USE,
                get(conversations::one)
                    .put(conversations::save)
                    .delete(conversations::forget),
            );
        self.notebook_routes(routes)
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "AI",
                label: "Chat",
                path: "/chat",
                permission: USE,
            },
            NavEntry {
                section: "AI",
                label: "Models",
                path: "/models",
                permission: USE,
            },
        ]
    }
}
