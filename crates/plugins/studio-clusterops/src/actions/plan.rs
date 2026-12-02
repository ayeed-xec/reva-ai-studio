use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use studio_cluster::kubernetes::patches::{self, merge};
use studio_cluster::kubernetes::{Eviction, Kind, ObjectRef};
use time::OffsetDateTime;

use super::{Action, Outcome, Refusal, Risk, valid_group};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::{Node, Pod};
use crate::serving::{ChangeSeed, engine};
use crate::{backup, models, nodes, serving};

#[derive(Debug, Serialize)]
pub(crate) struct Plan {
    pub(crate) action: Action,
    pub(crate) risk: Risk,
    pub(crate) summary: String,
    pub(crate) impact: Vec<String>,
    pub(crate) before: Value,
    pub(crate) after: Value,
    pub(crate) fingerprint: String,
    pub(crate) confirm_by_typing: Option<String>,
    pub(crate) dry_run_only: bool,
    pub(crate) steps: Vec<&'static str>,
    #[serde(skip)]
    pub(crate) work: Work,
    #[serde(skip)]
    target: Target,
    #[serde(skip)]
    patch: Value,
    #[serde(skip)]
    evict: Vec<(String, String)>,
}

#[derive(Debug, Default)]
pub(crate) struct Target {
    pub(crate) kind: Option<Kind>,
    pub(crate) namespace: Option<String>,
    pub(crate) name: String,
}

#[derive(Debug, Default)]
pub(crate) enum Work {
    #[default]
    Patch,
    Create,
    Begin(ChangeSeed),
}

pub(crate) struct Draft {
    pub(crate) summary: String,
    pub(crate) impact: Vec<String>,
    pub(crate) before: Value,
    pub(crate) patch: Value,
    pub(crate) evict: Vec<(String, String)>,
    pub(crate) target: Target,
    pub(crate) work: Work,
}

pub(crate) async fn prepare(
    console: &Console,
    action: &Action,
    now: OffsetDateTime,
) -> Result<Plan, ConsoleFailure> {
    let draft = match action {
        Action::Cordon { server } => pause(&nodes::node(console, server).await?, true)?,
        Action::Uncordon { server } => pause(&nodes::node(console, server).await?, false)?,
        Action::Drain { server } => {
            let node = nodes::node(console, server).await?;
            empty(console, &node, &nodes::pods_on(console, server).await?)?
        }
        Action::SetGroup { server, group } => regroup(
            console,
            &nodes::node(console, server).await?,
            group.as_deref(),
        )?,
        Action::RestartService { namespace, service } => {
            restart(console, namespace, service, now).await?
        }
        Action::ScanModelFolders { server } => models::scan(console, server, now).await?,
        Action::DownloadModel {
            server,
            repository,
            folder,
            dataset,
            token_secret,
        } => {
            let secret = token_secret
                .as_deref()
                .map(str::trim)
                .filter(|secret| !secret.is_empty());
            models::download(console, server, repository, folder, *dataset, secret, now).await?
        }
        Action::RemoveModelFolder {
            server,
            folder,
            dataset,
        } => models::remove(console, server, folder, *dataset, now).await?,
        Action::ScaleEngine { engine, running } => engine::scale(console, engine, *running).await?,
        Action::TuneEngine {
            engine,
            gpu_memory_percent,
            longest_request,
        } => engine::tune(console, engine, *gpu_memory_percent, *longest_request).await?,
        Action::SetToolCalling {
            engine,
            parser,
            chat_template,
        } => engine::tools(console, engine, parser.as_deref(), chat_template.as_deref()).await?,
        Action::SwitchModel { model } => serving::switch(console, model).await?,
        Action::AddEngine {
            tier,
            copy_from,
            model,
        } => serving::add(console, tier, copy_from, model).await?,
        Action::RemoveEngine { engine } => serving::remove(console, engine).await?,
        Action::SnapshotVolume { namespace, volume } => {
            backup::snapshot(console, namespace, volume, now).await?
        }
    };
    let mut after = draft.before.clone();
    match draft.work {
        Work::Create => after.clone_from(&draft.patch),
        Work::Patch | Work::Begin(_) => merge(&mut after, &draft.patch),
    }
    if !draft.evict.is_empty() {
        after["programs"] = json!([]);
    }
    let fingerprint = fingerprint(&draft.before, &draft.evict);
    Ok(Plan {
        steps: match &draft.work {
            Work::Begin(seed) => seed.kind.step_titles(),
            Work::Patch | Work::Create => Vec::new(),
        },
        work: draft.work,
        risk: action.risk(),
        confirm_by_typing: (action.risk() == Risk::High).then(|| action.target().to_owned()),
        action: action.clone(),
        summary: draft.summary,
        impact: draft.impact,
        before: draft.before,
        after,
        fingerprint,
        dry_run_only: console.dry_run_only,
        target: draft.target,
        patch: draft.patch,
        evict: draft.evict,
    })
}

pub(crate) async fn execute(console: &Console, plan: &Plan) -> (Outcome, String) {
    let object = |kind| ObjectRef {
        kind,
        namespace: plan.target.namespace.as_deref(),
        name: &plan.target.name,
    };
    let changed = match (&plan.work, plan.target.kind) {
        (Work::Create, Some(kind)) => console
            .cluster
            .apply(object(kind), &plan.patch)
            .await
            .map(|_| ()),
        (Work::Patch, Some(kind)) if plan.patch != json!({}) => console
            .cluster
            .patch(object(kind), &plan.patch)
            .await
            .map(|_| ()),
        _ => Ok(()),
    };
    if let Err(error) = changed {
        return (Outcome::Failed, format!("Nothing was changed: {error}."));
    }
    if plan.evict.is_empty() {
        return (Outcome::Done, format!("Done: {}.", plan.summary));
    }
    let mut moved = Vec::new();
    let mut stayed = Vec::new();
    for (namespace, name) in &plan.evict {
        match console.cluster.evict(namespace, name).await {
            Ok(Eviction::Evicted | Eviction::Gone) => moved.push(name.as_str()),
            Ok(Eviction::Blocked(_)) => stayed.push(name.as_str()),
            Err(error) => {
                return (
                    Outcome::Failed,
                    format!(
                        "Moved {} programs ({}), then stopped: {error}.",
                        moved.len(),
                        moved.join(", ")
                    ),
                );
            }
        }
    }
    if stayed.is_empty() {
        (
            Outcome::Done,
            format!("Moved {} programs off {}.", moved.len(), plan.target.name),
        )
    } else {
        (
            Outcome::PartlyDone,
            format!(
                "Moved {} programs off {}. {} stay for now because moving them would take their service down: {}. Try again once their other copies are ready.",
                moved.len(),
                plan.target.name,
                stayed.len(),
                stayed.join(", ")
            ),
        )
    }
}

fn node_state(node: &Node) -> Value {
    json!({
        "metadata": { "labels": node.metadata.labels },
        "spec": { "unschedulable": node.spec.unschedulable },
    })
}

fn node_target(node: &Node) -> Target {
    Target {
        kind: Some(Kind::NODES),
        namespace: None,
        name: node.metadata.name.clone(),
    }
}

fn pause(node: &Node, stop: bool) -> Result<Draft, Refusal> {
    let name = &node.metadata.name;
    if node.spec.unschedulable == stop {
        return Err(Refusal::NothingToChange(if stop {
            format!("{name} already takes no new work.")
        } else {
            format!("{name} already takes new work.")
        }));
    }
    Ok(Draft {
        summary: if stop {
            format!("Pause new work on {name}")
        } else {
            format!("Allow new work on {name}")
        },
        impact: if stop {
            vec![
                format!("No new programs will start on {name}."),
                "Programs already running there keep running.".to_owned(),
            ]
        } else {
            vec![format!("New programs can start on {name} again.")]
        },
        before: node_state(node),
        patch: if stop {
            patches::cordon()
        } else {
            patches::uncordon()
        },
        evict: Vec::new(),
        target: node_target(node),
        work: Work::Patch,
    })
}

fn empty(console: &Console, node: &Node, pods: &[Pod]) -> Result<Draft, Refusal> {
    let name = &node.metadata.name;
    let (staying, moving): (Vec<&Pod>, Vec<&Pod>) =
        pods.iter().partition(|pod| pod.stays_on_its_server());
    if moving.is_empty() && node.spec.unschedulable {
        return Err(Refusal::NothingToChange(format!(
            "{name} already takes no new work and has nothing to move off."
        )));
    }
    let on_gpus = moving
        .iter()
        .filter(|pod| {
            console
                .gpu_resources
                .iter()
                .any(|resource| pod.wants(resource) > 0)
        })
        .count();
    let mut impact = vec![format!("No new programs will start on {name}.")];
    impact.push(if moving.is_empty() {
        "Nothing needs to move off.".to_owned()
    } else {
        format!(
            "{} programs are moved off and restart on another server of their group if there is room: {}.",
            moving.len(),
            moving
                .iter()
                .map(|pod| pod.metadata.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    });
    if on_gpus > 0 {
        impact.push(format!(
            "{on_gpus} of them use GPUs. Their users lose work that is not saved."
        ));
    }
    if !staying.is_empty() {
        impact.push(format!(
            "{} system programs stay, because they run on every server.",
            staying.len()
        ));
    }
    let mut before = node_state(node);
    before["programs"] = json!(
        moving
            .iter()
            .map(|pod| format!("{}/{}", pod.metadata.namespace, pod.metadata.name))
            .collect::<Vec<_>>()
    );
    Ok(Draft {
        summary: format!("Move all work off {name}"),
        impact,
        before,
        patch: if node.spec.unschedulable {
            json!({})
        } else {
            patches::cordon()
        },
        evict: moving
            .iter()
            .map(|pod| (pod.metadata.namespace.clone(), pod.metadata.name.clone()))
            .collect(),
        target: node_target(node),
        work: Work::Patch,
    })
}

fn regroup(console: &Console, node: &Node, group: Option<&str>) -> Result<Draft, Refusal> {
    let name = &node.metadata.name;
    if let Some(group) = group.filter(|group| !valid_group(group)) {
        return Err(Refusal::BadGroup(group.to_owned()));
    }
    let current = node
        .metadata
        .labels
        .get(&console.pool_label)
        .map(String::as_str);
    if current == group {
        return Err(Refusal::NothingToChange(format!(
            "{name} is already in {}.",
            describe_group(group)
        )));
    }
    Ok(Draft {
        summary: match group {
            Some(group) => format!("Move {name} to the {group} group"),
            None => format!("Take {name} out of its group"),
        },
        impact: vec![
            format!(
                "{name} moves from {} to {}.",
                describe_group(current),
                describe_group(group)
            ),
            format!(
                "Programs that ask for {} no longer start here. Programs already running keep running.",
                describe_group(current)
            ),
        ],
        before: node_state(node),
        patch: patches::label(&console.pool_label, group),
        evict: Vec::new(),
        target: node_target(node),
        work: Work::Patch,
    })
}

fn describe_group(group: Option<&str>) -> String {
    group.map_or_else(
        || "no group".to_owned(),
        |group| format!("the {group} group"),
    )
}

async fn restart(
    console: &Console,
    namespace: &str,
    service: &str,
    now: OffsetDateTime,
) -> Result<Draft, ConsoleFailure> {
    if !console.watches(namespace) {
        return Err(ConsoleFailure::NotWatched(namespace.to_owned()));
    }
    let deployment: Value = console
        .cluster
        .get(ObjectRef {
            kind: Kind::DEPLOYMENTS,
            namespace: Some(namespace),
            name: service,
        })
        .await?
        .ok_or_else(|| {
            ConsoleFailure::Missing(format!(
                "There is no service named {service} in {namespace}. Reload the Fix a problem page."
            ))
        })?;
    let copies = deployment["spec"]["replicas"].as_u64().unwrap_or(1);
    Ok(Draft {
        summary: format!("Restart {service}"),
        impact: vec![
            format!("All {copies} copies of {service} in {namespace} restart one after another."),
            "Requests to it may fail for a minute or two while it restarts.".to_owned(),
        ],
        before: json!({
            "spec": {
                "replicas": copies,
                "template": { "metadata": { "annotations": deployment["spec"]["template"]["metadata"]["annotations"] } },
            },
        }),
        patch: patches::restart(now),
        evict: Vec::new(),
        target: Target {
            kind: Some(Kind::DEPLOYMENTS),
            namespace: Some(namespace.to_owned()),
            name: service.to_owned(),
        },
        work: Work::Patch,
    })
}

fn fingerprint(before: &Value, evict: &[(String, String)]) -> String {
    let mut digest = Sha256::new();
    digest.update(before.to_string());
    for (namespace, name) in evict {
        digest.update(format!("\n{namespace}/{name}"));
    }
    format!("{:x}", digest.finalize())
}

#[cfg(test)]
impl Plan {
    pub(crate) fn for_test(action: Action, fingerprint: &str) -> Self {
        Self {
            risk: action.risk(),
            confirm_by_typing: None,
            action,
            summary: String::new(),
            impact: Vec::new(),
            before: Value::Null,
            after: Value::Null,
            fingerprint: fingerprint.to_owned(),
            dry_run_only: false,
            steps: Vec::new(),
            work: Work::Patch,
            target: Target::default(),
            patch: Value::Null,
            evict: Vec::new(),
        }
    }
}
