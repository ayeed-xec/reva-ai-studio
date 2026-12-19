#![forbid(unsafe_code)]

mod anthropic;
mod budget;
mod budget_http;
mod domain;
mod error;
mod gateway;
mod http;
mod jobs;
mod keys;
mod keys_http;
mod live;
mod meter;
mod metering;
mod openai;
mod private;
mod sampling;
mod scheduler;
mod service;
mod store;
mod tiers;
mod tools;
mod usage;
mod usage_http;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{delete, get, post, put};
use sqlx::PgPool;
use studio_plugin::events::{AccountDisabled, NotebookStopped};
use studio_plugin::{
    JobHandler, NavEntry, Permission, Plugin, PluginState, PolicyField, Routes, Subscription,
};
use studio_ports::inference::InferenceBackend;
use studio_ports::lab_hours::LabHours;
use studio_ports::labs::LabAccess;
use studio_ports::metering::ChatMeter;
use studio_ports::traces::{ModelTraces, NoTraces};

pub use live::ClassModelUsage;
pub use private::{NoPrivateModels, PrivateModels};

use crate::gateway::Gateway as Shared;

pub use crate::service::{access_key_owner, revoke_everything};

pub const USE: Permission = Permission::new("gateway.use");
pub const CONFIGURE: Permission = Permission::new("gateway.configure");
pub const USE_RESEARCH_MODELS: Permission = Permission::new("gateway.use_research_models");
pub const VIEW_OWN_USAGE: Permission = Permission::new("gateway.view_own_usage");
pub const VIEW_BATCH_USAGE: Permission = Permission::new("gateway.view_batch_usage");

pub const PERMISSIONS: &[Permission] = &[
    USE,
    CONFIGURE,
    USE_RESEARCH_MODELS,
    VIEW_OWN_USAGE,
    VIEW_BATCH_USAGE,
];
pub use budget::ENFORCE_BUDGETS;
pub use tools::{
    MAX_FILE_MIB, MAX_IMAGE_MIB, MAX_IMAGES, MAX_MESSAGES, MAX_TOOL_SCHEMA_KIB, MAX_TOOLS,
};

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
        Self::with_traces(inference, labs, private, Arc::new(NoTraces))
    }

    pub fn with_traces(
        inference: Arc<dyn InferenceBackend>,
        labs: Arc<dyn LabAccess>,
        private: Arc<dyn PrivateModels>,
        traces: Arc<dyn ModelTraces>,
    ) -> Self {
        Self {
            shared: Arc::new(Shared::with_private(inference, labs, private, traces)),
        }
    }
}

impl Gateway {
    #[must_use]
    pub fn served_at(self, studio: &str) -> Self {
        self.shared.serve_at(studio);
        self
    }

    #[must_use]
    pub fn reading_lab_hours(self, hours: Arc<dyn LabHours>) -> Self {
        self.shared.read_lab_hours(hours);
        self
    }

    pub fn class_model_usage(&self, pool: PgPool) -> ClassModelUsage {
        ClassModelUsage::new(pool, Arc::clone(&self.shared))
    }

    pub fn chat_meter(&self) -> Arc<dyn ChatMeter<PluginState>> {
        Arc::new(meter::GatewayMeter::new(Arc::clone(&self.shared)))
    }
}

fn api_routes(routes: Routes, shared: &Extension<Arc<Shared>>) -> Routes {
    routes
        .route("/v1/models", USE, get(openai::models).layer(shared.clone()))
        .route(
            "/v1/chat/completions",
            USE,
            openai::chat_route(shared.clone()),
        )
        .route(
            "/v1/completions",
            USE,
            openai::completion_route(shared.clone()),
        )
        .route(
            "/v1/embeddings",
            USE,
            post(openai::embeddings).layer(shared.clone()),
        )
        .route(
            "/v1/messages",
            USE,
            anthropic::messages_route(shared.clone()),
        )
        .route("/v1/messages/count_tokens", USE, anthropic::count_route())
}

fn key_routes(routes: Routes, shared: Extension<Arc<Shared>>) -> Routes {
    routes
        .route(
            "/access-keys",
            USE,
            get(keys_http::mine).post(keys_http::create),
        )
        .route("/access-keys/{id}", USE, delete(keys_http::revoke_mine))
        .route(
            "/access-keys/guide",
            USE,
            get(keys_http::guide).layer(shared),
        )
        .route(
            "/access-keys/settings",
            CONFIGURE,
            get(keys_http::settings).put(keys_http::save_settings),
        )
        .route("/access-keys/all", CONFIGURE, get(keys_http::everyone))
        .route("/access-keys/usage", CONFIGURE, get(keys_http::usage))
        .route(
            "/access-keys/{id}/revoke",
            CONFIGURE,
            post(keys_http::revoke_any),
        )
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
        PERMISSIONS
    }

    fn scoped_permissions(&self) -> &'static [Permission] {
        &[VIEW_BATCH_USAGE]
    }

    fn policies(&self) -> &'static [PolicyField] {
        &[
            budget::ENFORCE_BUDGETS,
            budget::RAW_USAGE_DAYS,
            metering::FIRST_TOKEN_WAIT,
            tools::MAX_TOOLS,
            tools::MAX_TOOL_SCHEMA_KIB,
            tools::MAX_MESSAGES,
            tools::MAX_IMAGES,
            tools::MAX_IMAGE_MIB,
            tools::MAX_FILE_MIB,
        ]
    }

    fn routes(&self) -> Routes {
        let shared = Extension(Arc::clone(&self.shared));
        let routes = api_routes(Routes::new(), &shared)
            .route(
                "/tokens",
                USE,
                get(http::tokens)
                    .post(http::mint_token)
                    .layer(shared.clone()),
            )
            .route("/tokens/{id}", USE, delete(http::revoke_token))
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
            .route("/queue", CONFIGURE, get(http::queue).layer(shared.clone()))
            .route("/usage", CONFIGURE, get(http::usage))
            .route(
                "/playground-limits",
                USE,
                get(http::playground_limits).layer(shared.clone()),
            )
            .route("/usage/me", VIEW_OWN_USAGE, get(usage_http::mine))
            .route("/usage/report", VIEW_OWN_USAGE, get(usage_http::report))
            .route("/usage/export", VIEW_OWN_USAGE, get(usage_http::export))
            .route(
                "/usage/people/{user}",
                VIEW_OWN_USAGE,
                get(usage_http::person),
            )
            .route(
                "/budgets",
                CONFIGURE,
                get(budget_http::book).put(budget_http::save),
            )
            .route("/budgets/{id}", CONFIGURE, delete(budget_http::remove))
            .route(
                "/budgets/people/{user}",
                CONFIGURE,
                get(budget_http::person),
            )
            .route(
                "/budgets/people/{user}/top-up",
                CONFIGURE,
                post(budget_http::top_up),
            )
            .route(
                "/budgets/people/{user}/lift",
                CONFIGURE,
                post(budget_http::lift),
            )
            .route("/warm-up", CONFIGURE, post(http::warm_up));
        key_routes(routes, shared)
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "AI",
                label: "Access keys",
                path: "/access-keys",
                permission: USE,
            },
            NavEntry {
                section: "AI",
                label: "My usage",
                path: "/usage",
                permission: VIEW_OWN_USAGE,
            },
            NavEntry {
                section: "Teaching",
                label: "Batch usage",
                path: "/teaching/usage",
                permission: VIEW_BATCH_USAGE,
            },
            NavEntry {
                section: "Administration",
                label: "Model gateway",
                path: "/admin/gateway",
                permission: CONFIGURE,
            },
            NavEntry {
                section: "Administration",
                label: "Token usage",
                path: "/admin/usage",
                permission: CONFIGURE,
            },
            NavEntry {
                section: "Administration",
                label: "Token budgets",
                path: "/admin/budgets",
                permission: CONFIGURE,
            },
            NavEntry {
                section: "Administration",
                label: "Everyone's access keys",
                path: "/admin/access-keys",
                permission: CONFIGURE,
            },
            NavEntry {
                section: "Administration",
                label: "Access key rules",
                path: "/admin/settings/access-keys",
                permission: CONFIGURE,
            },
        ]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        let mut handlers = jobs::handlers(&self.shared);
        handlers.push(JobHandler::new(
            |job: RevokeDisabled, state: PluginState| async move {
                keys::revoke_disabled(&state, job.0.user).await.map(drop)
            },
        ));
        handlers
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        vec![
            Subscription::new(
                "gateway.revoke_notebook_tokens",
                |stopped: NotebookStopped, state: PluginState| async move {
                    service::revoke_lab_tokens(&state, stopped.user, &stopped.lab).await
                },
            ),
            Subscription::new(
                "gateway.revoke_disabled_account",
                |disabled: AccountDisabled, state: PluginState| async move {
                    keys::revoke_disabled(&state, disabled.user).await.map(drop)
                },
            ),
        ]
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(crate) struct RevokeDisabled(pub(crate) studio_plugin::events::DisabledAccountJob);

impl studio_plugin::Job for RevokeDisabled {
    const KIND: &'static str = studio_plugin::events::REVOKE_GATEWAY_ACCESS_JOB;
    const MAX_ATTEMPTS: std::num::NonZeroU32 = std::num::NonZeroU32::MIN.saturating_add(19);
}
