use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU32;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use studio_compute::names::{ImageRef, LabelKey, LabelValue, WorkloadName};
use studio_compute::workload::{ClaimMount, GpuRequest, WorkloadKind, WorkloadSpec};
use studio_plugin::UserId;
use studio_ports::value::InvalidValue;
use uuid::Uuid;

use crate::config::Settings;

pub(crate) const STOP_GRACE: Duration = Duration::from_secs(120);
const USER_LABEL: &str = "studio.reva.edu.in/user";
const EXPERIMENT_LABEL: &str = "studio.reva.edu.in/experiment";
const WORKLOAD_PREFIX: &str = "experiment-";
const CHECKPOINT_VARIABLE: &str = "CHECKPOINT_DIR";
const CONTAINER: &str = "experiment";
const CHECKPOINT_VOLUME: &str = "checkpoints";
const SECONDS_PER_HOUR: u64 = 3600;
const IMAGE_GROUP: u32 = 10001;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub(crate) struct JobId(Uuid);

impl JobId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Uuid::parse_str(text).ok().map(Self)
    }

    pub(crate) fn as_uuid(self) -> Uuid {
        self.0
    }

    pub(crate) fn workload_name(self, attempt: i32) -> Result<WorkloadName, InvalidValue> {
        WorkloadName::new(format!("{WORKLOAD_PREFIX}{}-{attempt}", self.0.simple()))
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

pub(crate) struct Experiment<'a> {
    pub(crate) id: JobId,
    pub(crate) attempt: i32,
    pub(crate) owner: UserId,
    pub(crate) image: &'a ImageRef,
    pub(crate) command: &'a [String],
    pub(crate) gpu_shares: NonZeroU32,
    pub(crate) max_run_hours: NonZeroU32,
    pub(crate) checkpoint_dir: &'a str,
    pub(crate) datasets: &'a [ClaimMount],
}

pub(crate) fn checkpoint_dir(settings: &Settings, owner: UserId, folder: &str) -> String {
    format!("{}/{}/{folder}/", settings.checkpoint_root, owner.as_uuid())
}

pub(crate) fn workload(
    experiment: &Experiment<'_>,
    settings: &Settings,
) -> Result<WorkloadSpec, InvalidValue> {
    let label = |key: &str, value: String| Ok((LabelKey::new(key)?, LabelValue::new(value)?));
    let labels = [
        label(USER_LABEL, experiment.owner.as_uuid().to_string())?,
        label(EXPERIMENT_LABEL, experiment.id.to_string())?,
    ]
    .into_iter()
    .fold(settings.queue_labels.clone(), |labels, (key, value)| {
        labels.with(key, value)
    });
    let limit = u64::from(experiment.max_run_hours.get()).saturating_mul(SECONDS_PER_HOUR);
    let owner = experiment.owner.as_uuid().to_string();
    Ok(WorkloadSpec {
        namespace: settings.namespace.clone(),
        name: experiment.id.workload_name(experiment.attempt)?,
        kind: WorkloadKind::BatchJob,
        image: experiment.image.clone(),
        command: experiment.command.to_vec(),
        labels,
        gpu: Some(GpuRequest {
            resource: settings.gpu_resource.clone(),
            count: experiment.gpu_shares,
        }),
        pinned_node: None,
        memory_mib: settings.memory_mib,
        env: BTreeMap::from([(
            CHECKPOINT_VARIABLE.to_owned(),
            experiment.checkpoint_dir.to_owned(),
        )]),
        volumes: std::iter::once(ClaimMount {
            claim: settings.checkpoint_claim.clone(),
            mount_path: format!("{}/{owner}", settings.checkpoint_root),
            sub_path: Some(owner),
            read_only: false,
        })
        .chain(experiment.datasets.iter().cloned())
        .collect(),
        deadline: Some(Duration::from_secs(limit)),
    })
}

pub(crate) fn manifest(spec: &WorkloadSpec) -> Value {
    let labels: serde_json::Map<String, Value> = spec
        .labels
        .iter()
        .map(|(key, value)| (key.to_string(), Value::String(value.to_string())))
        .collect();
    let memory = format!("{}Mi", spec.memory_mib);
    let env: Vec<Value> = spec
        .env
        .iter()
        .map(|(name, value)| json!({ "name": name, "value": value }))
        .collect();
    let volumes: Vec<Value> = spec
        .volumes
        .iter()
        .map(|mount| json!({ "name": CHECKPOINT_VOLUME, "persistentVolumeClaim": { "claimName": mount.claim.as_str() } }))
        .collect();
    let mounts: Vec<Value> = spec
        .volumes
        .iter()
        .map(|mount| json!({ "name": CHECKPOINT_VOLUME, "mountPath": mount.mount_path, "subPath": mount.sub_path }))
        .collect();
    let mut limits = serde_json::Map::from_iter([("memory".to_owned(), json!(memory))]);
    if let Some(gpu) = &spec.gpu {
        limits.insert(gpu.resource.to_string(), json!(gpu.count.to_string()));
    }
    json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": { "name": spec.name.as_str(), "namespace": spec.namespace.as_str(), "labels": labels },
        "spec": {
            "backoffLimit": 0,
            "activeDeadlineSeconds": spec.deadline.map(|deadline| deadline.as_secs()),
            "template": {
                "metadata": { "labels": labels },
                "spec": {
                    "restartPolicy": "Never",
                    "automountServiceAccountToken": false,
                    "hostNetwork": false,
                    "hostPID": false,
                    "hostIPC": false,
                    "securityContext": {
                        "runAsNonRoot": true,
                        "seccompProfile": { "type": "RuntimeDefault" },
                        "fsGroup": IMAGE_GROUP,
                        "fsGroupChangePolicy": "OnRootMismatch",
                    },
                    "volumes": volumes,
                    "containers": [{
                        "name": CONTAINER,
                        "image": spec.image.as_str(),
                        "command": spec.command,
                        "env": env,
                        "resources": { "limits": limits, "requests": { "memory": memory } },
                        "volumeMounts": mounts,
                        "securityContext": {
                            "privileged": false,
                            "allowPrivilegeEscalation": false,
                            "capabilities": { "drop": ["ALL"] },
                        },
                    }],
                },
            },
        },
    })
}
