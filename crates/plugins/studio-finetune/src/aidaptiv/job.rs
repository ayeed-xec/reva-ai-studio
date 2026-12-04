use serde_json::{Value, json};
use studio_compute::finetune::NAMESPACE;
use studio_plugin::UserId;

use crate::aidaptiv::config::AidaptivSettings;
use crate::aidaptiv::files::{CONFIG_DIR, Files, OFFLOAD_ROOT, Plan};
use crate::config::MODEL_ROOT;
use crate::job::{RUN_LABEL, USER_LABEL};

pub(crate) const ENTRY_SCRIPT: &str = include_str!("entry.sh");
pub(crate) const CONTAINER: &str = "aidaptiv";
pub(crate) const DEVICE_RECORD: &str = "/run/reva-gpu/kubelet_internal_checkpoint";
const MANAGED_BY: &str = "app.kubernetes.io/managed-by";
const MANAGER: &str = "reva-ai-studio";
const QUEUE_LABEL: &str = "kueue.x-k8s.io/queue-name";
const ENGINE_LABEL: &str = "studio.reva.edu.in/engine";
const STOP_GRACE_SECONDS: u64 = 120;
const KEEP_FINISHED_SECONDS: u64 = 7 * 24 * 3_600;

pub(crate) struct JobPlan<'a> {
    pub(crate) name: &'a str,
    pub(crate) owner: UserId,
    pub(crate) offload_claim: &'a str,
    pub(crate) plan: &'a Plan<'a>,
    pub(crate) files: &'a Files,
}

pub(crate) fn manifest(job: &JobPlan<'_>, aidaptiv: &AidaptivSettings) -> Value {
    let plan = job.plan;
    let labels = json!({
        MANAGED_BY: MANAGER,
        ENGINE_LABEL: "aidaptiv",
        USER_LABEL: job.owner.as_uuid().to_string(),
        RUN_LABEL: plan.run.to_string(),
    });
    let mut job_labels = labels.clone();
    job_labels[QUEUE_LABEL] = json!(aidaptiv.local_queue.as_str());
    let (selector_key, selector_value) = &aidaptiv.node_selector;
    let memory = format!("{}Mi", aidaptiv.memory_mib);
    json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": {
            "name": job.name,
            "namespace": NAMESPACE,
            "labels": job_labels,
        },
        "spec": {
            "suspend": true,
            "backoffLimit": 0,
            "activeDeadlineSeconds": u64::from(aidaptiv.max_hours.get()) * 3_600,
            "ttlSecondsAfterFinished": KEEP_FINISHED_SECONDS,
            "template": {
                "metadata": { "labels": labels },
                "spec": {
                    "restartPolicy": "Never",
                    "automountServiceAccountToken": false,
                    "terminationGracePeriodSeconds": STOP_GRACE_SECONDS,
                    "nodeSelector": { selector_key.as_str(): selector_value.as_str() },
                    "volumes": volumes(job, aidaptiv),
                    "containers": [{
                        "name": CONTAINER,
                        "image": aidaptiv.image.as_str(),
                        "imagePullPolicy": "IfNotPresent",
                        "command": ["/bin/bash", "-c", ENTRY_SCRIPT],
                        "env": env(job, aidaptiv),
                        "resources": {
                            "limits": { aidaptiv.gpu_resource.as_str(): "1", "memory": memory },
                            "requests": { "memory": memory },
                        },
                        "securityContext": { "privileged": true },
                        "volumeMounts": mounts(aidaptiv),
                    }],
                },
            },
        },
    })
}

fn volumes(job: &JobPlan<'_>, aidaptiv: &AidaptivSettings) -> Value {
    let mut volumes = vec![
        json!({ "name": "offload", "persistentVolumeClaim": { "claimName": job.offload_claim } }),
        json!({
            "name": "gpu-record",
            "hostPath": { "path": aidaptiv.device_checkpoint, "type": "File" },
        }),
    ];
    volumes.extend(aidaptiv.mounts.iter().enumerate().map(|(index, mount)| {
        json!({
            "name": format!("shared-{index}"),
            "persistentVolumeClaim": {
                "claimName": mount.claim.as_str(),
                "readOnly": mount.read_only,
            },
        })
    }));
    Value::Array(volumes)
}

fn mounts(aidaptiv: &AidaptivSettings) -> Value {
    let mut mounts = vec![
        json!({ "name": "offload", "mountPath": OFFLOAD_ROOT }),
        json!({ "name": "gpu-record", "mountPath": DEVICE_RECORD, "readOnly": true }),
    ];
    mounts.extend(aidaptiv.mounts.iter().enumerate().map(|(index, mount)| {
        json!({
            "name": format!("shared-{index}"),
            "mountPath": mount.mount_path,
            "readOnly": mount.read_only,
        })
    }));
    Value::Array(mounts)
}

fn env(job: &JobPlan<'_>, aidaptiv: &AidaptivSettings) -> Value {
    let plan = job.plan;
    let mut env = vec![json!({
        "name": "REVA_POD_UID",
        "valueFrom": { "fieldRef": { "fieldPath": "metadata.uid" } },
    })];
    let values = [
        ("REVA_GPU_RESOURCE", aidaptiv.gpu_resource.to_string()),
        ("REVA_DEVICE_CHECKPOINT", DEVICE_RECORD.to_owned()),
        ("REVA_PROGRAM", aidaptiv.program.clone()),
        ("REVA_CONFIG_DIR", CONFIG_DIR.to_owned()),
        ("REVA_OFFLOAD_DIR", plan.offload_dir()),
        ("REVA_OUTPUT_DIR", plan.output_dir()),
        ("REVA_DATA_PATH", plan.data_path()),
        ("REVA_ENV_CONFIG", job.files.env.clone()),
        ("REVA_EXP_CONFIG", job.files.exp.clone()),
        ("REVA_DATA_CONFIG", job.files.dataset.clone()),
        ("HF_HUB_OFFLINE", "1".to_owned()),
        ("HF_HUB_CACHE", MODEL_ROOT.to_owned()),
    ];
    env.extend(
        values
            .into_iter()
            .map(|(name, value)| json!({ "name": name, "value": value })),
    );
    Value::Array(env)
}
