mod actions;
mod model;
mod size;

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use studio_cluster::kubernetes::{ClusterError, Kind};

pub(crate) use actions::{delete, expand, snapshot};

use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::serving::NAMESPACE as INFERENCE_NAMESPACE;
use crate::sessions::{HOME_PREFIX, NAMESPACE as FINETUNE_NAMESPACE};
use model::{Claim, LonghornNode, LonghornSnapshot, LonghornVolume, Usage, Volume};

pub(crate) const LONGHORN_NAMESPACE: &str = "longhorn-system";
const MONITORING_NAMESPACE: &str = "cattle-monitoring-system";
const LONGHORN_NODES: Kind = Kind::custom("longhorn.io", "v1beta2", "nodes", true);
pub(crate) const USED_BYTES: &str = "kubelet_volume_stats_used_bytes";
pub(crate) const CAPACITY_BYTES: &str = "kubelet_volume_stats_capacity_bytes";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Purpose {
    ResearcherHome,
    SharedFiles,
    Monitoring,
    Other,
}

impl Purpose {
    fn of(namespace: &str, name: &str) -> Self {
        if namespace == FINETUNE_NAMESPACE && name.starts_with(HOME_PREFIX) {
            Self::ResearcherHome
        } else if namespace == FINETUNE_NAMESPACE || namespace == INFERENCE_NAMESPACE {
            Self::SharedFiles
        } else if namespace == MONITORING_NAMESPACE {
            Self::Monitoring
        } else {
            Self::Other
        }
    }

    fn words(self) -> &'static str {
        match self {
            Self::ResearcherHome => "A researcher's home folder",
            Self::SharedFiles => "Shared model, dataset or cache files",
            Self::Monitoring => "Dashboards and monitoring history",
            Self::Other => "Other storage",
        }
    }

    fn kept_because(self) -> Option<&'static str> {
        match self {
            Self::ResearcherHome => None,
            Self::SharedFiles => Some(
                "It holds shared model, dataset or cache files that people and running models use. The console never deletes it. To retire a model's storage, follow the runbook Remove a model's storage.",
            ),
            Self::Monitoring => Some(
                "It holds the dashboards and monitoring history, and deleting it removes them. The console does not delete it.",
            ),
            Self::Other => Some("The console deletes only a researcher's home folder."),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reclaim {
    Delete,
    Retain,
    Unknown,
}

impl Reclaim {
    fn of(policy: Option<&str>) -> Self {
        match policy {
            Some("Delete") => Self::Delete,
            Some("Retain") => Self::Retain,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct StorageVolume {
    namespace: String,
    name: String,
    purpose: Purpose,
    purpose_words: &'static str,
    owner: Option<String>,
    status: String,
    size_gb: Option<u64>,
    requested_gb: Option<u64>,
    used_gb: Option<u64>,
    reclaim: Reclaim,
    used_by: Vec<String>,
    snapshots: usize,
    last_snapshot: Option<String>,
    can_expand: bool,
    can_snapshot: bool,
    can_delete: bool,
    not_deletable_because: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub(crate) struct FreeSpace {
    server: String,
    free_gb: u64,
    total_gb: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct StorageList {
    volumes: Vec<StorageVolume>,
    free_space: Vec<FreeSpace>,
    longhorn_readable: bool,
    usage_readable: bool,
}

struct Longhorn {
    volumes: Vec<LonghornVolume>,
    snapshots: Vec<LonghornSnapshot>,
    nodes: Vec<LonghornNode>,
}

async fn longhorn(console: &Console) -> Result<Longhorn, ClusterError> {
    let cluster = &console.cluster;
    Ok(Longhorn {
        volumes: cluster
            .list(Kind::LONGHORN_VOLUMES, Some(LONGHORN_NAMESPACE), &[])
            .await?,
        snapshots: cluster
            .list(Kind::LONGHORN_SNAPSHOTS, Some(LONGHORN_NAMESPACE), &[])
            .await?,
        nodes: cluster
            .list(LONGHORN_NODES, Some(LONGHORN_NAMESPACE), &[])
            .await?,
    })
}

pub(crate) async fn volume_stat(
    console: &Console,
    metric: &str,
) -> Result<BTreeMap<(String, String), u64>, ClusterError> {
    let usage: Usage = console
        .cluster
        .service_get(
            &console.prometheus,
            &format!("/api/v1/query?query={metric}"),
        )
        .await?;
    Ok(usage
        .data
        .result
        .into_iter()
        .filter_map(|sample| {
            let key = (
                sample.metric.get("namespace")?.clone(),
                sample.metric.get("persistentvolumeclaim")?.clone(),
            );
            let bytes = sample
                .value
                .get(1)?
                .as_str()?
                .split('.')
                .next()?
                .parse()
                .ok()?;
            Some((key, bytes))
        })
        .collect())
}

async fn owners(console: &Console) -> BTreeMap<String, String> {
    match console.rancher.users(None).await {
        Ok(users) => users
            .into_iter()
            .filter_map(|user| Some((user.id, user.username?)))
            .collect(),
        Err(error) => {
            tracing::warn!(%error, "home folder owners could not be named");
            BTreeMap::new()
        }
    }
}

fn warn_unreadable<T>(what: &str, result: Result<T, ClusterError>) -> Option<T> {
    result
        .inspect_err(|error| tracing::warn!(%error, "{what} could not be read"))
        .ok()
}

pub(crate) async fn volumes(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<StorageList>, ConsoleFailure> {
    let claims: Vec<Claim> = console
        .cluster
        .list(Kind::PERSISTENT_VOLUME_CLAIMS, None, &[])
        .await?;
    let backing: Vec<Volume> = console
        .cluster
        .list(Kind::PERSISTENT_VOLUMES, None, &[])
        .await?;
    let longhorn = warn_unreadable("Longhorn", longhorn(&console).await);
    let usage = warn_unreadable(
        "the storage usage figures",
        volume_stat(&console, USED_BYTES).await,
    );
    let names = owners(&console).await;
    let volumes = claims
        .iter()
        .map(|claim| {
            let volume = claim
                .spec
                .volume_name
                .as_deref()
                .and_then(|name| backing.iter().find(|pv| pv.metadata.name == name));
            view(claim, volume, longhorn.as_ref(), usage.as_ref(), &names)
        })
        .collect();
    let free_space = longhorn.as_ref().map_or_else(Vec::new, |longhorn| {
        longhorn
            .nodes
            .iter()
            .map(|node| FreeSpace {
                server: node.metadata.name.clone(),
                free_gb: size::whole_gigabytes(
                    node.status
                        .disk_status
                        .values()
                        .map(|disk| disk.storage_available)
                        .sum(),
                ),
                total_gb: size::whole_gigabytes(
                    node.status
                        .disk_status
                        .values()
                        .map(|disk| disk.storage_maximum)
                        .sum(),
                ),
            })
            .collect()
    });
    Ok(Json(StorageList {
        volumes,
        free_space,
        longhorn_readable: longhorn.is_some(),
        usage_readable: usage.is_some(),
    }))
}

fn view(
    claim: &Claim,
    volume: Option<&Volume>,
    longhorn: Option<&Longhorn>,
    usage: Option<&BTreeMap<(String, String), u64>>,
    names: &BTreeMap<String, String>,
) -> StorageVolume {
    let (namespace, name) = (&claim.metadata.namespace, &claim.metadata.name);
    let purpose = Purpose::of(namespace, name);
    let backing_name = claim.spec.volume_name.as_deref().unwrap_or_default();
    let mine: Vec<&LonghornSnapshot> = longhorn.map_or_else(Vec::new, |longhorn| {
        longhorn
            .snapshots
            .iter()
            .filter(|snapshot| snapshot.spec.volume == backing_name)
            .collect()
    });
    let storage = |quantities: &BTreeMap<String, String>| {
        quantities
            .get("storage")
            .and_then(|quantity| size::parse_bytes(quantity))
            .map(size::whole_gigabytes)
    };
    StorageVolume {
        purpose,
        purpose_words: purpose.words(),
        owner: (purpose == Purpose::ResearcherHome)
            .then(|| name.strip_prefix(HOME_PREFIX).unwrap_or(name))
            .map(|id| names.get(id).map_or_else(|| id.to_owned(), Clone::clone)),
        status: claim
            .status
            .phase
            .clone()
            .unwrap_or_else(|| "Unknown".to_owned()),
        size_gb: storage(&claim.status.capacity),
        requested_gb: storage(&claim.spec.resources.requests),
        used_gb: usage
            .and_then(|usage| usage.get(&(namespace.clone(), name.clone())))
            .copied()
            .map(size::whole_gigabytes),
        reclaim: Reclaim::of(
            volume.and_then(|pv| pv.spec.persistent_volume_reclaim_policy.as_deref()),
        ),
        used_by: longhorn.map_or_else(Vec::new, |longhorn| {
            longhorn
                .volumes
                .iter()
                .filter(|lv| lv.metadata.name == backing_name)
                .flat_map(|lv| &lv.status.kubernetes_status.workloads_status)
                .map(|workload| workload.pod_name.clone())
                .collect()
        }),
        snapshots: mine.len(),
        last_snapshot: mine
            .iter()
            .filter_map(|snapshot| snapshot.status.creation_time.clone())
            .max(),
        can_expand: purpose == Purpose::ResearcherHome,
        can_snapshot: is_longhorn(volume),
        can_delete: purpose == Purpose::ResearcherHome,
        not_deletable_because: purpose.kept_because(),
        namespace: namespace.clone(),
        name: name.clone(),
    }
}

fn is_longhorn(volume: Option<&Volume>) -> bool {
    volume
        .and_then(|pv| pv.spec.csi.as_ref())
        .is_some_and(|csi| csi.driver == "driver.longhorn.io")
}
