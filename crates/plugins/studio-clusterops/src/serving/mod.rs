mod change;
pub(crate) mod engine;
mod store;

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use studio_cluster::kubernetes::{Kind, ObjectRef};
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

pub(crate) use change::{ChangeKind, ChangeView, Move, begin};

use crate::actions::{Draft, EngineModel, Refusal, Work};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::models;
use crate::nodes;
use crate::objects::{Deployment, Node, Pod, whole_count};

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
    namespace: String,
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
        let namespace = Some(console.serving.namespace.as_str());
        let pods: Vec<Pod> = console.cluster.list(Kind::PODS, namespace, &[]).await?;
        let runtimes: Vec<Value> = console
            .cluster
            .list(Kind::VLLM_RUNTIMES, namespace, &[])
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

pub(crate) fn belongs_to(pod: &str, deployment: &str) -> bool {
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
    let namespace = Some(console.serving.namespace.as_str());
    let installed = console
        .cluster
        .get::<Value>(ObjectRef {
            kind: CUSTOM_TYPES,
            namespace: None,
            name: ENGINE_TYPE,
        })
        .await?
        .is_some();
    let runtimes: Vec<Value> = if installed {
        console
            .cluster
            .list(Kind::VLLM_RUNTIMES, namespace, &[])
            .await?
    } else {
        Vec::new()
    };
    let deployments: Vec<Deployment> = console
        .cluster
        .list(Kind::DEPLOYMENTS, namespace, &[])
        .await?;
    let ready = |name: &str| {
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
                    let found = ready(&name);
                    Part {
                        role,
                        ready: found.map_or(0, |deployment| deployment.status.ready_replicas),
                        wanted: found.map(|deployment| deployment.spec.replicas.unwrap_or(1)),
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
                        ready(engine::name(runtime))
                            .map_or(0, |deployment| deployment.status.ready_replicas),
                    )
                })
                .collect(),
        })
        .collect();
    Ok(Json(Serving {
        namespace: console.serving.namespace.clone(),
        checks: vec![ServingCheck {
            label: "The model serving add-on is installed",
            ok: installed,
            detail: if installed {
                "The cluster knows the engine type (VLLMRuntime)."
            } else {
                "The cluster has no engine type (VLLMRuntime). Install the production-stack serving add-on first; the runbook Set up a model serving tier lists the steps."
            },
        }],
        tiers,
        changes: change::recent(&state).await?,
    }))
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

pub(crate) async fn switch(
    console: &Console,
    model: &EngineModel,
) -> Result<Draft, ConsoleFailure> {
    engine::check(model)?;
    let runtime = engine::runtime(console, &model.engine).await?;
    let tier = engine::tier(console, &runtime)?;
    let wanted = engine::model_patch(&runtime, model);
    let before = engine::state(&runtime);
    let mut after = before.clone();
    studio_cluster::kubernetes::patches::merge(&mut after, &wanted);
    if after == before {
        return Err(Refusal::NothingToChange(format!(
            "{} already serves {} with these settings.",
            model.engine, model.served_name
        ))
        .into());
    }
    let old = engine::served_name(&runtime).unwrap_or("its current model");
    let mut impact = vec![
        format!(
            "{} cannot chat for about 2-10 minutes while {} switches from {old} to {}.",
            people(&tier),
            model.engine,
            model.served_name
        ),
        "The steps run in order: stop the engine, restart the cache server, load the new model, recreate the engine, restart the router, then check that the tier answers.".to_owned(),
        format!(
            "Chat and the model lists show {} as soon as the router restarts. Tell people the new model name.",
            model.served_name
        ),
    ];
    impact.extend(models::missing_on_tier(console, &tier, &model.model_url).await?);
    Ok(Draft {
        summary: format!("Switch {} to {}", model.engine, model.served_name),
        impact,
        before,
        target: engine::runtime_target(console, &model.engine),
        work: Work::Begin(ChangeSeed {
            kind: ChangeKind::SwitchModel,
            tier,
            engine: model.engine.clone(),
            previous: engine::inverse(&runtime, &wanted),
            wanted: wanted.clone(),
        }),
        patch: wanted,
        evict: Vec::new(),
    })
}

pub(crate) async fn add(
    console: &Console,
    tier: &str,
    copy_from: &str,
    model: &EngineModel,
) -> Result<Draft, ConsoleFailure> {
    engine::check(model)?;
    let source = engine::runtime(console, copy_from).await?;
    let source_tier = engine::tier(console, &source)?;
    if source_tier != tier {
        return Err(Refusal::NotAllowed(format!(
            "{copy_from} runs on the {source_tier} tier's server. Copy an engine of the {tier} tier instead: a server label is never copied from one tier to another."
        ))
        .into());
    }
    if engine::find(console, &model.engine).await?.is_some() {
        return Err(Refusal::NotAllowed(format!(
            "There is already an engine named {}. Pick another name.",
            model.engine
        ))
        .into());
    }
    if !has_volume(console, &model.engine).await? {
        return Err(Refusal::NotAllowed(format!(
            "A new engine reads its model from a volume with the same name, and there is no volume named {}. Create it first with step 2 of the runbook Set up a model serving tier.",
            model.engine
        ))
        .into());
    }
    let free = free_gpus(console, tier).await?;
    if free == 0 {
        return Err(Refusal::NotAllowed(format!(
            "The {tier} tier's servers have no free GPU or GPU share. Stop another engine or wait for fine-tuning sessions to end."
        ))
        .into());
    }
    let mut wanted = json!({
        "apiVersion": "production-stack.vllm.ai/v1alpha1",
        "kind": "VLLMRuntime",
        "metadata": {
            "name": model.engine,
            "namespace": console.serving.namespace,
            "labels": source["metadata"]["labels"],
        },
        "spec": source["spec"],
    });
    studio_cluster::kubernetes::patches::merge(&mut wanted, &engine::model_patch(&source, model));
    let mut impact = vec![
        format!(
            "Creates the engine {} on the {tier} tier, set up like {copy_from}, serving {}.",
            model.engine, model.served_name
        ),
        format!(
            "It takes one of the {free} free GPUs or GPU shares on the {tier} servers; fine-tuning sessions cannot use it while the engine runs."
        ),
        format!(
            "When it has loaded, the cache server, the other engines and the router restart, so {} may get no answers for a few minutes.",
            people(tier)
        ),
    ];
    impact.extend(models::missing_on_tier(console, tier, &model.model_url).await?);
    Ok(Draft {
        summary: format!(
            "Add the engine {} serving {}",
            model.engine, model.served_name
        ),
        impact,
        before: json!({}),
        target: engine::runtime_target(console, &model.engine),
        work: Work::Begin(ChangeSeed {
            kind: ChangeKind::AddEngine,
            tier: tier.to_owned(),
            engine: model.engine.clone(),
            wanted: wanted.clone(),
            previous: Value::Null,
        }),
        patch: wanted,
        evict: Vec::new(),
    })
}

pub(crate) async fn remove(console: &Console, name: &str) -> Result<Draft, ConsoleFailure> {
    let runtime = engine::runtime(console, name).await?;
    let tier = engine::tier(console, &runtime)?;
    let scene = Scene::look(console).await?;
    let others: Vec<&str> = scene
        .engines(&tier)
        .into_iter()
        .map(engine::name)
        .filter(|other| *other != name)
        .collect();
    let served = engine::served_name(&runtime).unwrap_or(name);
    let mut before = engine::state(&runtime);
    before["engines_on_tier"] = json!(scene.engines(&tier).len());
    Ok(Draft {
        summary: format!("Remove the engine {name}"),
        impact: vec![
            if others.is_empty() {
                format!(
                    "{} have no model to chat with until an engine is added again: {name} is the only one.",
                    people(&tier)
                )
            } else {
                format!(
                    "{} lose the model {served}. {} keep working, though answers may fail for a few minutes while the cache server and router restart.",
                    people(&tier),
                    others.join(", ")
                )
            },
            format!(
                "The model volume {name} and the model's files stay on the server. The runbook Clean up after removing an engine says what to do with them."
            ),
            "You can roll back while the steps run; afterwards, add the engine again to undo this."
                .to_owned(),
        ],
        before,
        target: engine::runtime_target(console, name),
        work: Work::Begin(ChangeSeed {
            kind: ChangeKind::RemoveEngine,
            tier,
            engine: name.to_owned(),
            wanted: Value::Null,
            previous: json!({
                "apiVersion": runtime["apiVersion"],
                "kind": runtime["kind"],
                "metadata": {
                    "name": name,
                    "namespace": console.serving.namespace,
                    "labels": runtime["metadata"]["labels"],
                },
                "spec": runtime["spec"],
            }),
        }),
        patch: json!({ "metadata": null, "spec": null, "engines_on_tier": null }),
        evict: Vec::new(),
    })
}

async fn has_volume(console: &Console, name: &str) -> Result<bool, ConsoleFailure> {
    Ok(console
        .cluster
        .get::<Value>(ObjectRef {
            kind: Kind::PERSISTENT_VOLUME_CLAIMS,
            namespace: Some(&console.serving.namespace),
            name,
        })
        .await?
        .is_some())
}

async fn free_gpus(console: &Console, tier: &str) -> Result<u32, ConsoleFailure> {
    let selector = format!("{}={tier}", console.pool_label);
    let servers: Vec<Node> = console
        .cluster
        .list(Kind::NODES, None, &[("labelSelector", selector.as_str())])
        .await?;
    let mut free = 0_u32;
    for server in servers.iter().filter(|server| {
        server
            .metadata
            .labels
            .get(&console.pool_label)
            .map(String::as_str)
            == Some(tier)
    }) {
        let pods = nodes::pods_on(console, &server.metadata.name).await?;
        for resource in &console.gpu_resources {
            let total = whole_count(&server.status.allocatable, resource);
            let used = pods
                .iter()
                .map(|pod| pod.wants(resource))
                .fold(0, u32::saturating_add);
            free = free.saturating_add(total.saturating_sub(used));
        }
    }
    Ok(free)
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
