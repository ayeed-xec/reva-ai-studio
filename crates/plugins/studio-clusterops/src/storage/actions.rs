use serde_json::json;
use studio_cluster::kubernetes::{Kind, ObjectRef};
use time::OffsetDateTime;

use super::model::{Claim, LonghornNode, LonghornSnapshot, Volume};
use super::{LONGHORN_NAMESPACE, LONGHORN_NODES, Purpose, is_longhorn, size};
use crate::actions::{Call, Draft, Object, Refusal};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::Pod;
use studio_cluster::kubernetes::ClusterError;

const MANAGED_BY: &str = "app.kubernetes.io/managed-by";
const MANAGER: &str = "reva-ai-studio";

struct Found {
    claim: Claim,
    volume: Option<Volume>,
    purpose: Purpose,
}

async fn find(console: &Console, namespace: &str, name: &str) -> Result<Found, ConsoleFailure> {
    let claim: Claim = console
        .cluster
        .get(ObjectRef {
            kind: Kind::PERSISTENT_VOLUME_CLAIMS,
            namespace: Some(namespace),
            name,
        })
        .await?
        .ok_or_else(|| {
            ConsoleFailure::Missing(format!(
                "There is no storage volume named {name} in {namespace}. Reload Storage to see the current list."
            ))
        })?;
    let volume = match claim.spec.volume_name.as_deref() {
        Some(backing) => {
            console
                .cluster
                .get(ObjectRef {
                    kind: Kind::PERSISTENT_VOLUMES,
                    namespace: None,
                    name: backing,
                })
                .await?
        }
        None => None,
    };
    Ok(Found {
        purpose: Purpose::of(namespace, name),
        claim,
        volume,
    })
}

fn current_gigabytes(claim: &Claim) -> Option<u64> {
    claim
        .status
        .capacity
        .get("storage")
        .or_else(|| claim.spec.resources.requests.get("storage"))
        .and_then(|quantity| size::parse_bytes(quantity))
        .map(size::whole_gigabytes)
}

fn backing_name(found: &Found) -> Result<&str, Refusal> {
    found.claim.spec.volume_name.as_deref().ok_or_else(|| {
        Refusal::NotAllowed(format!(
            "{} is not attached to any storage yet, so there is nothing to change.",
            found.claim.metadata.name
        ))
    })
}

async fn snapshots_of(console: &Console, backing: &str) -> Result<Vec<String>, ClusterError> {
    let all: Vec<LonghornSnapshot> = console
        .cluster
        .list(Kind::LONGHORN_SNAPSHOTS, Some(LONGHORN_NAMESPACE), &[])
        .await?;
    Ok(all
        .into_iter()
        .filter(|snapshot| snapshot.spec.volume == backing)
        .map(|snapshot| snapshot.status.creation_time.unwrap_or_default())
        .collect())
}

async fn free_gigabytes(console: &Console) -> Result<u64, ClusterError> {
    let nodes: Vec<LonghornNode> = console
        .cluster
        .list(LONGHORN_NODES, Some(LONGHORN_NAMESPACE), &[])
        .await?;
    Ok(size::whole_gigabytes(
        nodes
            .iter()
            .flat_map(|node| node.status.disk_status.values())
            .map(|disk| disk.storage_available)
            .sum(),
    ))
}

pub(crate) async fn expand(
    console: &Console,
    namespace: &str,
    name: &str,
    size_gib: u32,
) -> Result<Draft, ConsoleFailure> {
    let found = find(console, namespace, name).await?;
    if found.purpose != Purpose::ResearcherHome {
        return Err(Refusal::NotAllowed(format!(
            "{name} is not a researcher's home folder. Only home folders are made bigger here; the cluster administrators size every other volume."
        ))
        .into());
    }
    let current = current_gigabytes(&found.claim).ok_or_else(|| {
        Refusal::NotAllowed(format!("The current size of {name} is not known yet."))
    })?;
    let wanted = u64::from(size_gib);
    if wanted < current {
        return Err(Refusal::Invalid(format!(
            "A volume can only grow, never shrink. {wanted} GB is smaller than the current {current} GB."
        ))
        .into());
    }
    if wanted == current {
        return Err(Refusal::NothingToChange(format!("{name} is already {current} GB.")).into());
    }
    let growth = wanted.saturating_sub(current);
    let mut impact = vec![
        format!("{name} grows from {current} GB to {wanted} GB, which is {growth} GB more."),
        "It can never be made smaller again.".to_owned(),
        "The researcher sees the new size after a short while. A session that is running does not need to restart.".to_owned(),
    ];
    match free_gigabytes(console).await {
        Ok(free) if free < growth => {
            return Err(Refusal::NotAllowed(format!(
                "Longhorn has only {free} GB free and this needs {growth} GB more. Free up space or add disks first."
            ))
            .into());
        }
        Ok(free) => impact.push(format!("Longhorn has {free} GB free across its disks.")),
        Err(error) => impact.push(format!(
            "The free space in Longhorn could not be checked ({error}). Check it on the Storage page first."
        )),
    }
    let quantity = size::quantity_of(size_gib);
    Ok(Draft::guarded(
        format!("Make the home folder {name} bigger"),
        impact,
        json!({ "volume": name, "size_gb": current }),
        json!({ "volume": name, "size_gb": wanted }),
        vec![Call::Patch {
            target: Object {
                kind: Kind::PERSISTENT_VOLUME_CLAIMS,
                namespace: Some(namespace.to_owned()),
                name: name.to_owned(),
            },
            patch: json!({ "spec": { "resources": { "requests": { "storage": quantity } } } }),
        }],
    ))
}

fn stamp(now: OffsetDateTime) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute()
    )
}

pub(crate) async fn snapshot(
    console: &Console,
    namespace: &str,
    name: &str,
    now: OffsetDateTime,
) -> Result<Draft, ConsoleFailure> {
    let found = find(console, namespace, name).await?;
    if !is_longhorn(found.volume.as_ref()) {
        return Err(Refusal::NotAllowed(format!(
            "{name} is not stored in Longhorn, so it cannot be snapshotted here."
        ))
        .into());
    }
    let backing = backing_name(&found)?;
    let existing = snapshots_of(console, backing).await?.len();
    let snapshot = format!("studio-{name}-{}", stamp(now));
    Ok(Draft::guarded(
        format!("Take a snapshot of {name}"),
        vec![
            format!(
                "Saves a point-in-time copy of {name} ({}) inside Longhorn.",
                found.purpose.words().to_lowercase()
            ),
            "Nothing stops. Sessions keep running, and the copy takes some extra space.".to_owned(),
            "The snapshot lives on the same disks as the volume, so it protects against deleting by mistake but not against a disk failing.".to_owned(),
        ],
        json!({ "volume": name, "snapshots": existing }),
        json!({ "volume": name, "snapshots": existing.saturating_add(1) }),
        vec![Call::Create {
            kind: Kind::LONGHORN_SNAPSHOTS,
            namespace: Some(LONGHORN_NAMESPACE.to_owned()),
            body: json!({
                "apiVersion": "longhorn.io/v1beta2",
                "kind": "Snapshot",
                "metadata": {
                    "name": snapshot,
                    "namespace": LONGHORN_NAMESPACE,
                    "labels": { MANAGED_BY: MANAGER },
                },
                "spec": { "volume": backing, "createSnapshot": true },
            }),
        }],
    ))
}

pub(crate) async fn delete(
    console: &Console,
    namespace: &str,
    name: &str,
) -> Result<Draft, ConsoleFailure> {
    let found = find(console, namespace, name).await?;
    if let Some(reason) = found.purpose.kept_because() {
        return Err(Refusal::NotAllowed(format!("{name} is not deleted here. {reason}")).into());
    }
    let pods: Vec<Pod> = console
        .cluster
        .list(Kind::PODS, Some(namespace), &[])
        .await?;
    if let Some(using) = pods
        .iter()
        .find(|pod| !pod.is_finished() && pod.claims().any(|claim| claim == name))
    {
        return Err(Refusal::NotAllowed(format!(
            "The session {} is still using {name}. Stop that session first.",
            using.metadata.name
        ))
        .into());
    }
    let reclaim = found
        .volume
        .as_ref()
        .and_then(|pv| pv.spec.persistent_volume_reclaim_policy.clone())
        .unwrap_or_else(|| "Unknown".to_owned());
    let snapshots = match found.claim.spec.volume_name.as_deref() {
        Some(backing) => snapshots_of(console, backing).await?.len(),
        None => 0,
    };
    let mut impact = vec![format!(
        "Deletes the home folder {name}. It cannot be undone from this console."
    )];
    impact.push(if reclaim == "Delete" {
        "Its reclaim policy is Delete, so every file in it is erased and cannot be recovered afterwards.".to_owned()
    } else {
        format!("Its reclaim policy is {reclaim}. Check on the Storage page what happens to the files before you go on.")
    });
    impact.push(if snapshots == 0 {
        "No snapshot of it exists. Take a snapshot first, unless you have written approval to delete without one.".to_owned()
    } else {
        format!("{snapshots} snapshot(s) of it exist in Longhorn.")
    });
    impact.push(
        "Never delete storage during routine cleanup. Do it only with a snapshot or written approval."
            .to_owned(),
    );
    Ok(Draft::guarded(
        format!("Delete the home folder {name}"),
        impact,
        json!({
            "volume": name,
            "size_gb": current_gigabytes(&found.claim),
            "reclaim_policy": reclaim,
            "snapshots": snapshots,
        }),
        json!({ "volume": null }),
        vec![Call::Delete {
            target: Object {
                kind: Kind::PERSISTENT_VOLUME_CLAIMS,
                namespace: Some(namespace.to_owned()),
                name: name.to_owned(),
            },
            uid: Some(found.claim.metadata.uid.clone()).filter(|uid| !uid.is_empty()),
            grace_seconds: None,
        }],
    ))
}
