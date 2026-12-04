mod actions;
mod answers;
mod change;
pub(crate) mod engine;
mod steps;
mod store;
mod view;

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use studio_cluster::kubernetes::{ClusterError, Kind, ObjectRef};
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

pub(crate) use actions::{add, remove, scale, switch, tools, tune};
pub(crate) use answers::{add_volume, answers};
pub(crate) use change::{ChangeKind, begin};
pub(crate) use engine::EngineModel;

use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::{Deployment, Pod};
use change::Move;
use view::ChangeView;

pub(crate) const NAMESPACE: &str = "reva-inference";
const CUSTOM_TYPES: Kind = Kind::custom(
    "apiextensions.k8s.io",
    "v1",
    "customresourcedefinitions",
    false,
);
const ENGINE_TYPE: &str = "vllmruntimes.production-stack.vllm.ai";
const PARTS: [(&str, &str); 3] = [
    ("router", "Router"),
    ("cache", "Cache server"),
    ("embed", "Embedder"),
];

#[derive(Debug)]
pub(crate) struct ChangeSeed {
    pub(crate) kind: ChangeKind,
    pub(crate) tier: String,
    pub(crate) engine: String,
    pub(crate) wanted: Value,
    pub(crate) previous: Value,
}

#[derive(Debug, Serialize)]
pub(crate) struct ServingCheck {
    label: &'static str,
    ok: bool,
    detail: &'static str,
}

#[derive(Debug, Serialize)]
pub(crate) struct Part {
    role: &'static str,
    name: String,
    ready: u32,
    wanted: Option<u32>,
}

#[derive(Debug, Serialize)]
pub(crate) struct TierView {
    name: String,
    people: String,
    parts: Vec<Part>,
    engines: Vec<engine::EngineView>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Serving {
    namespace: &'static str,
    checks: Vec<ServingCheck>,
    tiers: Vec<TierView>,
    changes: Vec<ChangeView>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ChangeStep {
    step: Move,
}

pub(crate) struct Scene {
    pods: Vec<Pod>,
    runtimes: Vec<Value>,
    pool_label: String,
}

impl Scene {
    pub(crate) async fn look(console: &Console) -> Result<Self, ConsoleFailure> {
        let pods: Vec<Pod> = console
            .cluster
            .list(Kind::PODS, Some(NAMESPACE), &[])
            .await?;
        let runtimes: Vec<Value> = console
            .cluster
            .list(Kind::VLLM_RUNTIMES, Some(NAMESPACE), &[])
            .await?;
        Ok(Self {
            pods: pods
                .into_iter()
                .filter(|pod| pod.metadata.deletion_timestamp.is_none())
                .collect(),
            runtimes: runtimes
                .into_iter()
                .filter(|runtime| runtime["metadata"]["deletionTimestamp"].is_null())
                .collect(),
            pool_label: console.pool_label.clone(),
        })
    }

    pub(crate) fn running(&self, deployment: &str) -> Vec<&Pod> {
        self.pods
            .iter()
            .filter(|pod| belongs_to(&pod.metadata.name, deployment))
            .collect()
    }

    pub(crate) fn ready(&self, deployment: &str) -> bool {
        let pods = self.running(deployment);
        !pods.is_empty()
            && pods.iter().all(|pod| {
                !pod.status.container_statuses.is_empty()
                    && pod
                        .status
                        .container_statuses
                        .iter()
                        .all(|status| status.ready)
            })
    }

    pub(crate) fn runtime(&self, engine: &str) -> Option<&Value> {
        self.runtimes
            .iter()
            .find(|runtime| engine::name(runtime) == engine)
    }

    pub(crate) fn engines(&self, tier: &str) -> Vec<&Value> {
        self.runtimes
            .iter()
            .filter(|runtime| engine::tier_of(&runtime["spec"], &self.pool_label) == Some(tier))
            .collect()
    }
}

fn belongs_to(pod: &str, deployment: &str) -> bool {
    pod.strip_prefix(deployment)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|rest| {
            let parts: Vec<&str> = rest.split('-').collect();
            parts.len() == 2 && parts.iter().all(|part| !part.is_empty())
        })
}

pub(crate) fn people(tier: &str) -> String {
    let mut letters = tier.chars();
    letters.next().map_or_else(String::new, |first| {
        format!("{}{}s", first.to_uppercase(), letters.as_str())
    })
}

pub(crate) async fn overview(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<Serving>, ConsoleFailure> {
    let installed = match console
        .cluster
        .get::<Value>(ObjectRef {
            kind: CUSTOM_TYPES,
            namespace: None,
            name: ENGINE_TYPE,
        })
        .await
    {
        Ok(found) => Some(found.is_some()),
        Err(ClusterError::Forbidden(_)) => None,
        Err(error) => return Err(error.into()),
    };
    let runtimes: Vec<Value> = if installed == Some(false) {
        Vec::new()
    } else {
        console
            .cluster
            .list(Kind::VLLM_RUNTIMES, Some(NAMESPACE), &[])
            .await?
    };
    let deployments: Vec<Deployment> = console
        .cluster
        .list(Kind::DEPLOYMENTS, Some(NAMESPACE), &[])
        .await?;
    let found = |name: &str| {
        deployments
            .iter()
            .find(|deployment| deployment.metadata.name == name)
    };
    let tiers = console
        .serving
        .tiers
        .iter()
        .map(|tier| TierView {
            name: tier.clone(),
            people: people(tier),
            parts: PARTS
                .iter()
                .map(|&(suffix, role)| {
                    let name = format!("{tier}-{suffix}");
                    let deployment = found(&name);
                    Part {
                        role,
                        ready: deployment.map_or(0, |deployment| deployment.status.ready_replicas),
                        wanted: deployment.map(|deployment| deployment.spec.replicas.unwrap_or(1)),
                        name,
                    }
                })
                .collect(),
            engines: runtimes
                .iter()
                .filter(|runtime| {
                    engine::tier_of(&runtime["spec"], &console.pool_label) == Some(tier)
                })
                .map(|runtime| {
                    engine::view(
                        runtime,
                        found(engine::name(runtime))
                            .map_or(0, |deployment| deployment.status.ready_replicas),
                    )
                })
                .collect(),
        })
        .collect();
    Ok(Json(Serving {
        namespace: NAMESPACE,
        checks: vec![ServingCheck {
            label: "The model serving add-on is installed",
            ok: installed.unwrap_or(false),
            detail: install_detail(installed),
        }],
        tiers,
        changes: change::recent(&state).await?,
    }))
}

fn install_detail(installed: Option<bool>) -> &'static str {
    match installed {
        Some(true) => "The cluster knows the engine type (VLLMRuntime).",
        Some(false) => {
            "The cluster has no engine type (VLLMRuntime). Install the production-stack serving add-on first; the runbook Set up a model serving tier lists the steps."
        }
        None => {
            "Unknown: the studio may not read customresourcedefinitions, so it cannot tell whether the serving add-on is installed. The engines below are listed anyway. Ask the cluster administrator for get customresourcedefinitions (RUNBOOK 9.13, Cluster rights)."
        }
    }
}

pub(crate) async fn step(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<ChangeStep>,
) -> Result<Json<ChangeView>, ConsoleFailure> {
    Ok(Json(
        change::advance(&state, &console, &caller, id, request.step).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_deployments_programs_from_a_similarly_named_one() {
        assert!(belongs_to("student-llm-5d9f7c6b8-x2k9q", "student-llm"));
        assert!(!belongs_to("student-llm2-5d9f7c6b8-x2k9q", "student-llm"));
        assert!(!belongs_to("student-llm-b-5d9f7c6b8-x2k9q", "student-llm"));
        assert!(!belongs_to("student-llm", "student-llm"));
    }

    #[test]
    fn names_the_people_of_a_tier() {
        assert_eq!(people("student"), "Students");
        assert_eq!(people("researcher"), "Researchers");
    }
}
