#![forbid(unsafe_code)]

mod domain;
mod error;
mod gateway;
mod http;
mod jobs;
mod live;
mod metering;
mod openai;
mod private;
mod scheduler;
mod service;
mod store;
mod tiers;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{delete, get, post, put};
use sqlx::PgPool;
use studio_plugin::events::NotebookStopped;
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, PluginState, Routes, Subscription};
use studio_ports::inference::InferenceBackend;
use studio_ports::labs::LabAccess;

pub use live::ClassModelUsage;
pub use private::{NoPrivateModels, PrivateModels};

use crate::gateway::Gateway as Shared;

pub use crate::service::access_key_owner;

pub const USE: Permission = Permission::new("gateway.use");
pub const CONFIGURE: Permission = Permission::new("gateway.configure");
pub const USE_RESEARCH_MODELS: Permission = Permission::new("gateway.use_research_models");

pub struct Gateway {
    shared: Arc<Shared>,
}

impl Gateway {
    pub fn new(inference: Arc<dyn InferenceBackend>, labs: Arc<dyn LabAccess>) -> Self {
        Self {
            shared: Arc::new(Shared::new(inference, labs)),
        }
    }

    pub fn with_private_models(
        inference: Arc<dyn InferenceBackend>,
        labs: Arc<dyn LabAccess>,
        private: Arc<dyn PrivateModels>,
    ) -> Self {
        Self {
            shared: Arc::new(Shared::with_private(inference, labs, private)),
        }
    }
}

impl Gateway {
    pub fn class_model_usage(&self, pool: PgPool) -> ClassModelUsage {
        ClassModelUsage::new(pool, Arc::clone(&self.shared))
    }
}

impl Plugin for Gateway {
    fn id(&self) -> &'static str {
        "gateway"
    }

    fn title(&self) -> &'static str {
        "Model gateway"
    }

    fn summary(&self) -> &'static str {
        "Lets notebooks, the playground and access keys use the class and research models."
    }

    fn permissions(&self) -> &'static [Permission] {
        &[USE, CONFIGURE, USE_RESEARCH_MODELS]
    }

    fn routes(&self) -> Routes {
        let shared = Extension(Arc::clone(&self.shared));
        Routes::new()
            .route("/v1/models", USE, get(openai::models).layer(shared.clone()))
            .route(
                "/v1/chat/completions",
                USE,
                post(openai::chat_completions).layer(shared.clone()),
            )
            .route(
                "/v1/embeddings",
                USE,
                post(openai::embeddings).layer(shared.clone()),
            )
            .route(
                "/tokens",
                USE,
                get(http::tokens)
                    .post(http::mint_token)
                    .layer(shared.clone()),
            )
            .route("/tokens/{id}", USE, delete(http::revoke_token))
            .route(
                "/access-keys",
                USE,
                get(http::access_keys).post(http::mint_access_key),
            )
            .route("/access-keys/{id}", USE, delete(http::revoke_access_key))
            .route(
                "/access-keys/holders",
                CONFIGURE,
                get(http::access_key_holders),
            )
            .route(
                "/settings",
                CONFIGURE,
                get(http::settings)
                    .put(http::save_settings)
                    .layer(shared.clone()),
            )
            .route("/labs", CONFIGURE, get(http::labs))
            .route(
                "/labs/{lab}",
                CONFIGURE,
                put(http::save_lab).delete(http::delete_lab),
            )
            .route("/people", CONFIGURE, get(http::people))
            .route(
                "/people/{user}",
                CONFIGURE,
                put(http::save_person).delete(http::delete_person),
            )
            .route(
                "/models",
                CONFIGURE,
                get(openai::models).layer(shared.clone()),
            )
            .route("/model-availability", CONFIGURE, get(http::models_off))
            .route(
                "/model-availability/{model}",
                CONFIGURE,
                put(http::switch_model),
            )
            .route("/queue", CONFIGURE, get(http::queue).layer(shared))
            .route("/usage", CONFIGURE, get(http::usage))
            .route("/warm-up", CONFIGURE, post(http::warm_up))
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "AI",
                label: "Playground",
                path: "/playground",
                permission: USE,
            },
            NavEntry {
                section: "AI",
                label: "Access keys",
                path: "/access-keys",
                permission: USE,
            },
            NavEntry {
                section: "Administration",
                label: "Model gateway",
                path: "/admin/gateway",
                permission: CONFIGURE,
            },
        ]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        jobs::handlers(&self.shared)
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        vec![Subscription::new(
            "gateway.revoke_notebook_tokens",
            |stopped: NotebookStopped, state: PluginState| async move {
                service::revoke_lab_tokens(&state, stopped.user, &stopped.lab).await
            },
        )]
    }
}
