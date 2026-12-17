use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::error::PlannerError;
use crate::gpus::cluster::ClusterNode;
use crate::gpus::{Changed, Gpu, GpuForm, GpuRole, planned_shares, store, valid_id};
use crate::service::{self, Actor, Ctx};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGpu {
    pub id: String,
    pub node: String,
    pub gpu_index: u32,
    pub memory_gb: Option<u32>,
    pub model: Option<String>,
    pub ready: bool,
    pub cordoned: bool,
    pub importable: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedGpu {
    pub id: String,
    pub node: String,
    pub gpu_index: u32,
    pub memory_gb: u32,
    pub cluster_memory_gb: u32,
    pub booked_turns: u32,
    pub ready: bool,
    pub cordoned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingGpu {
    pub id: String,
    pub node: String,
    pub gpu_index: u32,
    pub booked_turns: u32,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub source: String,
    pub nodes: Vec<ClusterNode>,
    pub nodes_without_gpus: u32,
    pub added: Vec<NewGpu>,
    pub changed: Vec<ChangedGpu>,
    pub missing: Vec<MissingGpu>,
    pub unchanged: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    #[serde(default)]
    pub add: Vec<String>,
    #[serde(default)]
    pub update: Vec<String>,
    #[serde(default)]
    pub retire: Vec<String>,
    #[serde(default)]
    pub override_reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub retired: Vec<String>,
}

#[derive(Debug)]
pub struct Applied {
    pub result: ImportResult,
    pub changed: Vec<Changed>,
    pub failure: Option<PlannerError>,
}

pub fn gpu_id(node: &str, index: u32) -> String {
    let suffix = format!("-g{index}");
    let mut slug = String::new();
    for character in node.trim().chars() {
        let character = character.to_ascii_lowercase();
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let room = 32usize.saturating_sub(suffix.len());
    let mut slug: String = slug.chars().take(room).collect();
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("node");
    }
    format!("{slug}{suffix}")
}

fn booked(gpu: &Gpu) -> u32 {
    gpu.shares.iter().map(|share| share.booked_turns).sum()
}

pub fn preview(source: &str, nodes: Vec<ClusterNode>, inventory: &[Gpu]) -> ImportPreview {
    let mut added = Vec::new();
    let mut changed = Vec::new();
    let mut unchanged = 0u32;
    for node in nodes.iter().filter(|node| node.gpu_count > 0) {
        for index in 0..node.gpu_count {
            let known = inventory
                .iter()
                .find(|gpu| gpu.node.trim() == node.name && gpu.gpu_index == index);
            match known {
                None => {
                    let id = gpu_id(&node.name, index);
                    let taken = inventory.iter().any(|gpu| gpu.id == id);
                    let note = if node.memory_gb.is_none() {
                        Some("The node has no nvidia.com/gpu.memory label; add this GPU by hand with its memory.".to_owned())
                    } else if taken || !valid_id(&id) {
                        Some(format!(
                            "The name {id} is already used; add this GPU by hand with another name."
                        ))
                    } else {
                        None
                    };
                    added.push(NewGpu {
                        importable: note.is_none(),
                        note,
                        id,
                        node: node.name.clone(),
                        gpu_index: index,
                        memory_gb: node.memory_gb,
                        model: node.model.clone(),
                        ready: node.ready,
                        cordoned: node.cordoned,
                    });
                }
                Some(gpu) => match node.memory_gb {
                    Some(memory) if memory != gpu.memory_gb => changed.push(ChangedGpu {
                        id: gpu.id.clone(),
                        node: node.name.clone(),
                        gpu_index: index,
                        memory_gb: gpu.memory_gb,
                        cluster_memory_gb: memory,
                        booked_turns: booked(gpu),
                        ready: node.ready,
                        cordoned: node.cordoned,
                    }),
                    _ => unchanged = unchanged.saturating_add(1),
                },
            }
        }
    }
    let missing = inventory
        .iter()
        .filter(|gpu| gpu.in_service)
        .filter_map(|gpu| {
            let reason = match nodes.iter().find(|node| node.name == gpu.node.trim()) {
                None => format!("The cluster has no node named {}.", gpu.node),
                Some(node) if gpu.gpu_index >= node.gpu_count => format!(
                    "Node {} reports {} GPUs, so GPU number {} is not there.",
                    node.name, node.gpu_count, gpu.gpu_index
                ),
                Some(_) => return None,
            };
            Some(MissingGpu {
                id: gpu.id.clone(),
                node: gpu.node.clone(),
                gpu_index: gpu.gpu_index,
                booked_turns: booked(gpu),
                reason,
            })
        })
        .collect();
    let nodes_without_gpus =
        u32::try_from(nodes.iter().filter(|node| node.gpu_count == 0).count()).unwrap_or(u32::MAX);
    ImportPreview {
        source: source.to_owned(),
        nodes: nodes
            .into_iter()
            .filter(|node| node.gpu_count > 0)
            .collect(),
        nodes_without_gpus,
        added,
        changed,
        missing,
        unchanged,
    }
}

fn stale(id: &str) -> PlannerError {
    PlannerError::Conflict(format!(
        "{id} is no longer in the import preview because the cluster or the GPU list changed. Open the preview again."
    ))
}

fn reason_of(request: &ImportRequest) -> Option<String> {
    request
        .override_reason
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

pub async fn apply(
    ctx: Ctx<'_>,
    actor: Actor,
    source: &str,
    nodes: Vec<ClusterNode>,
    request: &ImportRequest,
    now: OffsetDateTime,
) -> Result<Applied, PlannerError> {
    if request.add.is_empty() && request.update.is_empty() && request.retire.is_empty() {
        return Err(PlannerError::Invalid(
            "Choose at least one GPU to add, update or take out of service.".to_owned(),
        ));
    }
    let inventory = store::list(ctx, now).await?;
    let view = preview(source, nodes, &inventory);
    let reason = reason_of(request);
    let mut adds = Vec::new();
    for id in &request.add {
        let item = view
            .added
            .iter()
            .find(|item| &item.id == id)
            .ok_or_else(|| stale(id))?;
        let (true, Some(memory_gb)) = (item.importable, item.memory_gb) else {
            return Err(PlannerError::Invalid(
                item.note
                    .clone()
                    .unwrap_or_else(|| format!("{id} cannot be imported.")),
            ));
        };
        adds.push(GpuForm {
            id: item.id.clone(),
            node: item.node.clone(),
            gpu_index: item.gpu_index,
            memory_gb,
            role: GpuRole::Unassigned,
            in_service: true,
            override_reason: None,
        });
    }
    let settings = service::settings(ctx).await?;
    let mut edits = Vec::new();
    let mut disturbed = 0u32;
    for id in &request.update {
        let item = view
            .changed
            .iter()
            .find(|item| &item.id == id)
            .ok_or_else(|| stale(id))?;
        let gpu = inventory
            .iter()
            .find(|gpu| &gpu.id == id)
            .ok_or_else(|| stale(id))?;
        let in_use: u32 = gpu
            .shares
            .iter()
            .filter(|share| share.in_service)
            .map(|share| share.memory_gb)
            .sum();
        if in_use > item.cluster_memory_gb {
            return Err(PlannerError::Invalid(format!(
                "The shares in service on {id} use {in_use} GB, more than the {} GB the cluster reports. Lower the share size and make the shares again first.",
                item.cluster_memory_gb
            )));
        }
        planned_shares(gpu.role, item.cluster_memory_gb, &settings)?;
        disturbed = disturbed.saturating_add(item.booked_turns);
        edits.push(GpuForm {
            id: gpu.id.clone(),
            node: gpu.node.clone(),
            gpu_index: gpu.gpu_index,
            memory_gb: item.cluster_memory_gb,
            role: gpu.role,
            in_service: gpu.in_service,
            override_reason: reason.clone(),
        });
    }
    for id in &request.retire {
        let item = view
            .missing
            .iter()
            .find(|item| &item.id == id)
            .ok_or_else(|| stale(id))?;
        let gpu = inventory
            .iter()
            .find(|gpu| &gpu.id == id)
            .ok_or_else(|| stale(id))?;
        disturbed = disturbed.saturating_add(item.booked_turns);
        edits.push(GpuForm {
            id: gpu.id.clone(),
            node: gpu.node.clone(),
            gpu_index: gpu.gpu_index,
            memory_gb: gpu.memory_gb,
            role: gpu.role,
            in_service: false,
            override_reason: reason.clone(),
        });
    }
    if disturbed > 0 && reason.is_none() {
        return Err(PlannerError::Conflict(format!(
            "The chosen changes touch {disturbed} confirmed turns now or later. Move or cancel them first, or give a reason to override; the turns are kept and the override is recorded."
        )));
    }
    record(ctx, actor, source, &adds, &edits, now).await
}

async fn record(
    ctx: Ctx<'_>,
    actor: Actor,
    source: &str,
    adds: &[GpuForm],
    edits: &[GpuForm],
    now: OffsetDateTime,
) -> Result<Applied, PlannerError> {
    let mut result = ImportResult::default();
    let mut changed = Vec::new();
    let mut failure = None;
    for form in adds {
        if let Err(error) = store::add(ctx, actor, form, now).await {
            failure = Some((form.id.clone(), error));
            break;
        }
        result.added.push(form.id.clone());
    }
    if failure.is_none() {
        for form in edits {
            match store::edit(ctx, actor, &form.id, form, now).await {
                Ok(outcome) => {
                    if form.in_service {
                        result.updated.push(form.id.clone());
                    } else {
                        result.retired.push(form.id.clone());
                    }
                    changed.push(outcome);
                }
                Err(error) => {
                    failure = Some((form.id.clone(), error));
                    break;
                }
            }
        }
    }
    let mut parts = Vec::new();
    if !result.added.is_empty() {
        parts.push(format!("added {}", result.added.join(", ")));
    }
    if !result.updated.is_empty() {
        parts.push(format!("updated memory of {}", result.updated.join(", ")));
    }
    if !result.retired.is_empty() {
        parts.push(format!("took {} out of service", result.retired.join(", ")));
    }
    if let Some((id, error)) = &failure {
        parts.push(format!(
            "stopped at {id}: {}",
            error.to_string().chars().take(300).collect::<String>()
        ));
    }
    let note = format!(
        "imported GPUs from the cluster ({source}): {}",
        parts.join("; ")
    );
    let audited = match ctx.pool.acquire().await {
        Ok(mut connection) => {
            service::audit(
                &mut connection,
                actor.id,
                "/api/planner/gpus/import",
                &note,
                now,
            )
            .await
        }
        Err(error) => Err(error.into()),
    };
    Ok(Applied {
        result,
        changed,
        failure: failure.map(|(_, error)| error).or(audited.err()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpus::Share;

    fn node(name: &str, count: u32, memory: Option<u32>) -> ClusterNode {
        ClusterNode {
            name: name.to_owned(),
            ready: true,
            cordoned: false,
            gpu_count: count,
            allocatable: count,
            model: Some("NVIDIA-L40S".to_owned()),
            memory_gb: memory,
        }
    }

    fn gpu(id: &str, node: &str, index: u32, memory: u32) -> Gpu {
        Gpu {
            id: id.to_owned(),
            node: node.to_owned(),
            gpu_index: index,
            memory_gb: memory,
            role: GpuRole::StudentLab,
            in_service: true,
            shares: vec![Share {
                id: format!("{id}-0"),
                share_index: 0,
                memory_gb: 24,
                in_service: true,
                booked_turns: 2,
            }],
        }
    }

    #[test]
    fn ids_are_valid_and_short() {
        assert_eq!(gpu_id("gpu-node-1", 0), "gpu-node-1-g0");
        assert_eq!(gpu_id("GPU.Node_2", 3), "gpu-node-2-g3");
        let long = gpu_id(&"a".repeat(80), 7);
        assert!(valid_id(&long));
        assert_eq!(long.len(), 32);
    }

    #[test]
    fn diff_names_new_changed_missing_and_unchanged() {
        let inventory = vec![
            gpu("lab-a", "node-a", 0, 48),
            gpu("lab-b", "node-a", 1, 40),
            gpu("lab-c", "node-gone", 0, 48),
            gpu("lab-d", "node-a", 5, 48),
        ];
        let view = preview(
            "in_cluster",
            vec![
                node("node-a", 2, Some(48)),
                node("node-b", 1, None),
                node("cpu-1", 0, None),
            ],
            &inventory,
        );
        assert_eq!(view.unchanged, 1);
        assert_eq!(view.nodes_without_gpus, 1);
        assert_eq!(view.nodes.len(), 2);
        assert_eq!(
            view.changed
                .iter()
                .map(|item| (item.id.as_str(), item.cluster_memory_gb, item.booked_turns))
                .collect::<Vec<_>>(),
            vec![("lab-b", 48, 2)]
        );
        assert_eq!(
            view.missing
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["lab-c", "lab-d"]
        );
        assert_eq!(view.added.len(), 1);
        assert!(!view.added[0].importable);
        assert_eq!(view.added[0].id, "node-b-g0");
    }
}
