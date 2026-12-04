use serde_json::{Value, json};
use studio_cluster::kubernetes::patches::merge;
use studio_cluster::kubernetes::{Kind, ObjectRef};

use super::engine::{self, EngineModel};
use super::{ChangeKind, ChangeSeed, NAMESPACE, Scene, people};
use crate::actions::{Draft, Refusal};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::{Node, whole_count};
use crate::{models, nodes};

pub(crate) async fn switch(
    console: &Console,
    model: &EngineModel,
) -> Result<Draft, ConsoleFailure> {
    engine::check(model)?;
    let runtime = engine::runtime(console, &model.engine).await?;
    let tier = engine::tier(console, &runtime)?;
    let marked = EngineModel {
        embedding: model.embedding
            || models::is_embedding(console, &tier, &model.model_url).await?,
        ..model.clone()
    };
    let wanted = engine::model_patch(&runtime, &marked);
    let before = engine::state(&runtime);
    let mut after = before.clone();
    merge(&mut after, &wanted);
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
    impact.extend(
        models::serving_notes(
            console,
            &tier,
            &model.model_url,
            &runtime,
            model.gpu_memory_percent,
        )
        .await?,
    );
    Ok(Draft::stepwise(
        format!("Switch {} to {}", model.engine, model.served_name),
        impact,
        before,
        after,
        ChangeSeed {
            kind: ChangeKind::SwitchModel,
            tier,
            engine: model.engine.clone(),
            previous: engine::inverse(&runtime, &wanted),
            wanted,
        },
    ))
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
            "A new engine reads its model from a volume with the same name, and there is no volume named {}. Create it first with the runbook Add storage for a new model engine.",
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
            "namespace": NAMESPACE,
            "labels": source["metadata"]["labels"],
        },
        "spec": source["spec"],
    });
    let marked = EngineModel {
        embedding: model.embedding || models::is_embedding(console, tier, &model.model_url).await?,
        ..model.clone()
    };
    merge(&mut wanted, &engine::model_patch(&source, &marked));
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
    impact.extend(
        models::serving_notes(
            console,
            tier,
            &model.model_url,
            &source,
            model.gpu_memory_percent,
        )
        .await?,
    );
    Ok(Draft::stepwise(
        format!(
            "Add the engine {} serving {}",
            model.engine, model.served_name
        ),
        impact,
        json!({}),
        wanted.clone(),
        ChangeSeed {
            kind: ChangeKind::AddEngine,
            tier: tier.to_owned(),
            engine: model.engine.clone(),
            wanted,
            previous: Value::Null,
        },
    ))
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
    Ok(Draft::stepwise(
        format!("Remove the engine {name}"),
        vec![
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
        json!({ "engines_on_tier": others.len() }),
        ChangeSeed {
            kind: ChangeKind::RemoveEngine,
            tier,
            engine: name.to_owned(),
            wanted: Value::Null,
            previous: json!({
                "apiVersion": runtime["apiVersion"],
                "kind": runtime["kind"],
                "metadata": {
                    "name": name,
                    "namespace": NAMESPACE,
                    "labels": runtime["metadata"]["labels"],
                },
                "spec": runtime["spec"],
            }),
        },
    ))
}

pub(crate) async fn scale(
    console: &Console,
    engine: &str,
    running: bool,
) -> Result<Draft, ConsoleFailure> {
    let summary = if running {
        format!("Start {engine}")
    } else {
        format!("Stop {engine}")
    };
    let patch = json!({ "spec": { "deploymentConfig": { "replicas": u8::from(running) } } });
    settings(console, engine, patch, summary).await
}

pub(crate) async fn tune(
    console: &Console,
    engine: &str,
    gpu_memory_percent: Option<u8>,
    longest_request: Option<u32>,
) -> Result<Draft, ConsoleFailure> {
    if gpu_memory_percent.is_none() && longest_request.is_none() {
        return Err(Refusal::NothingToChange(
            "Give a new GPU memory share, a new longest request, or both.".to_owned(),
        )
        .into());
    }
    engine::check_memory(gpu_memory_percent, longest_request)?;
    let mut patch = json!({ "spec": {} });
    if let Some(percent) = gpu_memory_percent {
        patch["spec"]["vllmConfig"] = json!({ "gpuMemoryUtilization": engine::share(percent) });
    }
    if let Some(words) = longest_request {
        patch["spec"]["model"] = json!({ "maxModelLen": words });
    }
    settings(
        console,
        engine,
        patch,
        format!("Change the GPU memory and request size of {engine}"),
    )
    .await
}

pub(crate) async fn tools(
    console: &Console,
    engine: &str,
    parser: Option<&str>,
    template: Option<&str>,
) -> Result<Draft, ConsoleFailure> {
    engine::check_tools(parser, template)?;
    let summary = match parser {
        Some(parser) => format!("Turn on tool calling ({parser}) for {engine}"),
        None => format!("Turn off tool calling for {engine}"),
    };
    let patch = json!({ "spec": { "model": engine::tool_settings(parser, template) } });
    settings(console, engine, patch, summary).await
}

async fn settings(
    console: &Console,
    name: &str,
    patch: Value,
    summary: String,
) -> Result<Draft, ConsoleFailure> {
    let runtime = engine::runtime(console, name).await?;
    let tier = engine::tier(console, &runtime)?;
    let before = engine::state(&runtime);
    let mut after = before.clone();
    merge(&mut after, &patch);
    if after == before {
        return Err(Refusal::NothingToChange(format!("{name} already has these settings.")).into());
    }
    let served = engine::served_name(&runtime).unwrap_or(name);
    let stopping = patch["spec"]["deploymentConfig"]["replicas"] == json!(0);
    Ok(Draft::stepwise(
        summary,
        vec![
            if stopping {
                format!(
                    "{} cannot use {served} until you start {name} again.",
                    people(&tier)
                )
            } else {
                format!(
                    "{} cannot use {served} for about 2-10 minutes while {name} restarts.",
                    people(&tier)
                )
            },
            format!("Then the router {tier}-router restarts so it finds the engine again."),
            "The steps run one after another on the Model serving page, where you can follow them."
                .to_owned(),
        ],
        before,
        after,
        ChangeSeed {
            kind: ChangeKind::ChangeSettings,
            tier,
            engine: name.to_owned(),
            previous: engine::inverse(&runtime, &patch),
            wanted: patch,
        },
    ))
}

async fn has_volume(console: &Console, name: &str) -> Result<bool, ConsoleFailure> {
    Ok(console
        .cluster
        .get::<Value>(ObjectRef {
            kind: Kind::PERSISTENT_VOLUME_CLAIMS,
            namespace: Some(NAMESPACE),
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
