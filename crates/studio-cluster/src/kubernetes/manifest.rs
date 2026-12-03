use std::collections::BTreeMap;

use studio_compute::labels::Labels;
use studio_compute::workload::WorkloadSpec;
use studio_ports::gpu::NodeName;

use super::objects::{
    Affinity, Capabilities, ClaimSource, Container, EnvVar, Job, JobSpec, JobStatus, NodeAffinity,
    NodeSelector, NodeSelectorTerm, ObjectMeta, Pod, PodSecurityContext, PodSpec, PodStatus,
    PodTemplate, Quantities, Resources, SeccompProfile, SecurityContext, SelectorRequirement,
    Volume, VolumeMount,
};

pub const MANAGED_BY: &str = "app.kubernetes.io/managed-by";
pub const MANAGER: &str = "reva-ai-studio";
pub const JOB_NAME: &str = "batch.kubernetes.io/job-name";
pub const NODE_NAME_FIELD: &str = "metadata.name";
pub const MEMORY: &str = "memory";
const IMAGE_GROUP: u32 = 10001;
const CONTAINER: &str = "workload";
const VOLUME_PREFIX: &str = "volume-";
const ON_ROOT_MISMATCH: &str = "OnRootMismatch";

pub fn pod(spec: &WorkloadSpec) -> Pod {
    Pod {
        api_version: "v1".to_owned(),
        kind: "Pod".to_owned(),
        metadata: metadata(spec, spec.name.as_str()),
        spec: PodSpec {
            active_deadline_seconds: deadline_seconds(spec),
            ..pod_spec(spec)
        },
        status: PodStatus::default(),
    }
}

pub fn job(spec: &WorkloadSpec) -> Job {
    Job {
        api_version: "batch/v1".to_owned(),
        kind: "Job".to_owned(),
        metadata: metadata(spec, spec.name.as_str()),
        spec: JobSpec {
            backoff_limit: 0,
            active_deadline_seconds: deadline_seconds(spec),
            template: PodTemplate {
                metadata: metadata(spec, ""),
                spec: pod_spec(spec),
            },
        },
        status: JobStatus::default(),
    }
}

pub fn selector(matching: &Labels) -> String {
    std::iter::once(format!("{MANAGED_BY}={MANAGER}"))
        .chain(matching.iter().map(|(key, value)| format!("{key}={value}")))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn job_pods_selector(job: &str) -> String {
    format!("{MANAGED_BY}={MANAGER},{JOB_NAME}={job}")
}

fn metadata(spec: &WorkloadSpec, name: &str) -> ObjectMeta {
    let mut labels: BTreeMap<String, String> = spec
        .labels
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
    labels.insert(MANAGED_BY.to_owned(), MANAGER.to_owned());
    ObjectMeta {
        name: name.to_owned(),
        labels,
        ..ObjectMeta::default()
    }
}

fn pod_spec(spec: &WorkloadSpec) -> PodSpec {
    PodSpec {
        containers: vec![container(spec)],
        restart_policy: Some("Never".to_owned()),
        automount_service_account_token: Some(false),
        affinity: spec.pinned_node.as_ref().map(pinned_to),
        security_context: Some(PodSecurityContext {
            run_as_non_root: true,
            seccomp_profile: SeccompProfile {
                kind: "RuntimeDefault".to_owned(),
            },
            fs_group: Some(IMAGE_GROUP),
            fs_group_change_policy: Some(ON_ROOT_MISMATCH.to_owned()),
        }),
        volumes: spec
            .volumes
            .iter()
            .enumerate()
            .map(|(index, mount)| Volume {
                name: format!("{VOLUME_PREFIX}{index}"),
                persistent_volume_claim: Some(ClaimSource {
                    claim_name: mount.claim.to_string(),
                    read_only: mount.read_only,
                }),
            })
            .collect(),
        ..PodSpec::default()
    }
}

fn deadline_seconds(spec: &WorkloadSpec) -> Option<u64> {
    spec.deadline.map(|deadline| deadline.as_secs())
}

fn container(spec: &WorkloadSpec) -> Container {
    let memory = format!("{}Mi", spec.memory_mib);
    let mut limits = Quantities::from([(MEMORY.to_owned(), memory.clone())]);
    if let Some(gpu) = &spec.gpu {
        limits.insert(gpu.resource.to_string(), gpu.count.to_string());
    }
    Container {
        name: CONTAINER.to_owned(),
        image: spec.image.to_string(),
        command: spec.command.clone(),
        env: spec
            .env
            .iter()
            .map(|(name, value)| EnvVar {
                name: name.clone(),
                value: Some(value.clone()),
            })
            .collect(),
        resources: Resources {
            limits,
            requests: Quantities::from([(MEMORY.to_owned(), memory)]),
        },
        volume_mounts: spec
            .volumes
            .iter()
            .enumerate()
            .map(|(index, mount)| VolumeMount {
                name: format!("{VOLUME_PREFIX}{index}"),
                mount_path: mount.mount_path.clone(),
                sub_path: mount.sub_path.clone(),
                read_only: mount.read_only,
            })
            .collect(),
        security_context: Some(SecurityContext {
            privileged: false,
            allow_privilege_escalation: false,
            capabilities: Capabilities {
                drop: vec!["ALL".to_owned()],
            },
        }),
    }
}

fn pinned_to(node: &NodeName) -> Affinity {
    Affinity {
        node_affinity: NodeAffinity {
            required_during_scheduling_ignored_during_execution: NodeSelector {
                node_selector_terms: vec![NodeSelectorTerm {
                    match_fields: vec![SelectorRequirement {
                        key: NODE_NAME_FIELD.to_owned(),
                        operator: "In".to_owned(),
                        values: vec![node.to_string()],
                    }],
                }],
            },
        },
    }
}
