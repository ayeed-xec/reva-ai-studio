#![forbid(unsafe_code)]

mod http;
mod store;
mod teaching;

use std::convert::Infallible;
use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post};
use studio_plugin::{NavEntry, Permission, Plugin, PluginState, Routes};
use studio_ports::inference::InferenceBackend;
use studio_ports::metering::ChatMeter;
use studio_ports::roster::Roster;

pub const USE: Permission = Permission::new("chat.use");
const USE_RESEARCH_MODELS: Permission = Permission::new("gateway.use_research_models");

pub struct Chat {
    inference: Arc<dyn InferenceBackend>,
    meter: Arc<dyn ChatMeter<PluginState>>,
    roster: Arc<dyn Roster>,
}

impl Chat {
    pub fn new(
        inference: Arc<dyn InferenceBackend>,
        meter: Arc<dyn ChatMeter<PluginState>>,
        roster: Arc<dyn Roster>,
    ) -> Self {
        Self {
            inference,
            meter,
            roster,
        }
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
        &[USE]
    }

    fn routes(&self) -> Routes {
        let inference = Extension(Arc::clone(&self.inference));
        let meter = Extension(Arc::clone(&self.meter));
        Routes::new()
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
                    .layer::<_, Infallible>(Extension(Arc::clone(&self.roster))),
            )
            .route(
                "/tutoring/batches/{batch}",
                USE,
                get(teaching::batch).put(teaching::set_batch),
            )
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
