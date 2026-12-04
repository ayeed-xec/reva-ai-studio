use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use studio_cluster::kubernetes::patches::{self, merge};
use studio_cluster::kubernetes::{Eviction, Kind, ObjectRef};
use time::OffsetDateTime;

use super::calls::{self, Call};
use super::{Action, Outcome, Refusal, Risk, valid_group};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::models::copy::CopySeed;
use crate::objects::{Node, Pod};
use crate::serving::ChangeSeed;
use crate::{access, models, nodes, serving, sessions, storage};
use studio_plugin::PluginState;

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
    pub(crate) change: Option<ChangeSeed>,
    #[serde(skip)]
    pub(crate) copy: Option<CopySeed>,
    #[serde(skip)]
    target: Target,
    #[serde(skip)]
    patch: Value,
    #[serde(skip)]
    evict: Vec<(String, String)>,
    #[serde(skip)]
    calls: Vec<Call>,
}

#[derive(Debug, Default)]
struct Target {
    kind: Option<Kind>,
    namespace: Option<String>,
    name: String,
}

pub(crate) struct Draft {
    summary: String,
    impact: Vec<String>,
    before: Value,
    after: Option<Value>,
    patch: Value,
    evict: Vec<(String, String)>,
    calls: Vec<Call>,
    change: Option<ChangeSeed>,
    pub(crate) copy: Option<CopySeed>,
    target: Target,
}

impl Draft {
    pub(crate) fn guarded(
        summary: String,
        impact: Vec<String>,
        before: Value,
        after: Value,
        calls: Vec<Call>,
    ) -> Self {
        Self {
            summary,
            impact,
            before,
            after: Some(after),
            patch: json!({}),
            evict: Vec::new(),
            calls,
            change: None,
            copy: None,
            target: Target::default(),
        }
    }

    pub(crate) fn stepwise(
        summary: String,
        impact: Vec<String>,
        before: Value,
        after: Value,
        change: ChangeSeed,
    ) -> Self {
        Self {
            change: Some(change),
            ..Self::guarded(summary, impact, before, after, Vec::new())
        }
    }
}

pub(crate) async fn prepare(
    state: &PluginState,
    console: &Console,
    action: &Action,
) -> Result<Plan, ConsoleFailure> {
    let draft = draft(state, console, action, state.clock.now()).await?;
    let mut after = draft.after.unwrap_or_else(|| {
        let mut after = draft.before.clone();
        merge(&mut after, &draft.patch);
        after
    });
    if !draft.evict.is_empty() {
        after["programs"] = json!([]);
    }
    let fingerprint = fingerprint(&draft.before, &draft.evict);
    Ok(Plan {
        steps: draft
            .change
            .as_ref()
            .map_or_else(Vec::new, |change| change.kind.step_titles()),
        change: draft.change,
        copy: draft.copy,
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
        calls: draft.calls,
    })
}

async fn draft(
    state: &PluginState,
    console: &Console,
    action: &Action,
    now: OffsetDateTime,
) -> Result<Draft, ConsoleFailure> {
    Ok(match action {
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
        Action::AddUser {
            username,
            display_name,
            roles,
        } => access::add_user(console, username, display_name, roles).await?,
        Action::ActivateUser { username } => access::activate_user(console, username).await?,
        Action::AssignRole { username, role } => {
            access::assign_role(console, username, *role).await?
        }
        Action::RemoveRole { username, role } => {
            access::remove_role(console, username, *role).await?
        }
        Action::SetProjectRoles { username, roles } => {
            access::set_project_roles(console, username, roles).await?
        }
        Action::DeactivateUser { username } => access::deactivate_user(console, username).await?,
        Action::StopSession { user, force } => sessions::stop(console, user, *force).await?,
        Action::RestartSession { user } => sessions::restart(console, user).await?,
        Action::EditSessionSettings { changes } => {
            sessions::edit_settings(console, changes).await?
        }
        Action::EditSessionTemplate { pod_yaml } => {
            sessions::edit_template(console, pod_yaml).await?
        }
        Action::ExpandVolume {
            namespace,
            volume,
            size_gib,
        } => storage::expand(console, namespace, volume, *size_gib).await?,
        Action::SnapshotVolume { namespace, volume } => {
            storage::snapshot(console, namespace, volume, now).await?
        }
        Action::DeleteVolume { namespace, volume } => {
            storage::delete(console, namespace, volume).await?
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
        Action::CopyUploadedModel { upload, tier } => {
            models::copy_upload(state, console, *upload, tier, now).await?
        }
        Action::AddModelVolume { engine, copy_from } => {
            serving::add_volume(console, engine, copy_from).await?
        }
        Action::ScaleEngine { engine, running } => {
            serving::scale(console, engine, *running).await?
        }
        Action::TuneEngine {
            engine,
            gpu_memory_percent,
            longest_request,
        } => serving::tune(console, engine, *gpu_memory_percent, *longest_request).await?,
        Action::SetToolCalling {
            engine,
            parser,
            chat_template,
        } => serving::tools(console, engine, parser.as_deref(), chat_template.as_deref()).await?,
        Action::SwitchModel { model } => serving::switch(console, model).await?,
        Action::AddEngine {
            tier,
            copy_from,
            model,
        } => serving::add(console, tier, copy_from, model).await?,
        Action::RemoveEngine { engine } => serving::remove(console, engine).await?,
    })
}

pub(crate) async fn execute(console: &Console, plan: &Plan) -> (Outcome, String) {
    if !plan.calls.is_empty() {
        return calls::run(console, &plan.calls, &plan.summary).await;
    }
    let changed = match plan.target.kind {
        Some(kind) if plan.patch != json!({}) => console
            .cluster
            .patch(
                ObjectRef {
                    kind,
                    namespace: plan.target.namespace.as_deref(),
                    name: &plan.target.name,
                },
                &plan.patch,
            )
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
        after: None,
        patch: if stop {
            patches::cordon()
        } else {
            patches::uncordon()
        },
        evict: Vec::new(),
        calls: Vec::new(),
        change: None,
        copy: None,
        target: node_target(node),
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
        after: None,
        patch: if node.spec.unschedulable {
            json!({})
        } else {
            patches::cordon()
        },
        evict: moving
            .iter()
            .map(|pod| (pod.metadata.namespace.clone(), pod.metadata.name.clone()))
            .collect(),
        calls: Vec::new(),
        change: None,
        copy: None,
        target: node_target(node),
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
        after: None,
        patch: patches::label(&console.pool_label, group),
        evict: Vec::new(),
        calls: Vec::new(),
        change: None,
        copy: None,
        target: node_target(node),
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
        after: None,
        patch: patches::restart(now),
        evict: Vec::new(),
        calls: Vec::new(),
        change: None,
        copy: None,
        target: Target {
            kind: Some(Kind::DEPLOYMENTS),
            namespace: Some(namespace.to_owned()),
            name: service.to_owned(),
        },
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
            change: None,
            copy: None,
            target: Target::default(),
            patch: Value::Null,
            evict: Vec::new(),
            calls: Vec::new(),
        }
    }
}
