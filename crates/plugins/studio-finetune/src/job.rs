use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::time::Duration;

use serde::Serialize;
use studio_compute::labels::Labels;
use studio_compute::names::{LabelKey, LabelValue};
use studio_compute::workload::{ClaimMount, GpuRequest, WorkloadKind, WorkloadSpec};
use studio_plugin::UserId;
use studio_ports::value::InvalidValue;
use time::OffsetDateTime;

use crate::booking::Booking;
use crate::config::Settings;
use crate::domain::ArtefactKind;
use crate::run::RunId;
use crate::template::{BaseModel, DatasetName, Epochs, LoraRank, Template};

const BOOKING_LABEL: &str = "studio.reva.edu.in/booking";
pub(crate) const USER_LABEL: &str = "studio.reva.edu.in/user";
pub(crate) const RUN_LABEL: &str = "studio.reva.edu.in/finetune-run";
const CONTAINER: &str = "trainer";
const NODE_NAME_FIELD: &str = "metadata.name";
const MEMORY: &str = "memory";
const VOLUME_PREFIX: &str = "volume-";
const IMAGE_GROUP: u32 = 10001;

pub(crate) struct RunPlan<'a> {
    pub(crate) run: RunId,
    pub(crate) owner: UserId,
    pub(crate) booking: &'a Booking,
    pub(crate) template: Template,
    pub(crate) model: &'a BaseModel,
    pub(crate) dataset: &'a DatasetName,
    pub(crate) rank: LoraRank,
    pub(crate) epochs: Epochs,
    pub(crate) now: OffsetDateTime,
    pub(crate) stop_grace: Duration,
    pub(crate) resume: Option<RunId>,
}

pub(crate) struct TrainingJob {
    workload: WorkloadSpec,
}

impl TrainingJob {
    pub(crate) fn render(plan: &RunPlan<'_>, settings: &Settings) -> Result<Self, InvalidValue> {
        let mut command = settings.command.clone();
        command.extend([
            "--template".to_owned(),
            plan.template.id().to_owned(),
            "--base-model".to_owned(),
            plan.model.name.to_string(),
            "--dataset".to_owned(),
            plan.dataset.as_str().to_owned(),
            "--lora-rank".to_owned(),
            plan.rank.get().to_string(),
            "--epochs".to_owned(),
            plan.epochs.get().to_string(),
            "--output".to_owned(),
            plan.run.output(&settings.artefact_root),
        ]);
        let label = |key: &str, value: String| Ok((LabelKey::new(key)?, LabelValue::new(value)?));
        let (mut volumes, env) = settings.mounts_on(&plan.booking.slice.device.node);
        if let Some(earlier) = plan.resume {
            let adapter = earlier.artefact(&settings.artefact_root, ArtefactKind::Adapter);
            command.extend([
                "--resume-adapter".to_owned(),
                adapter.clone(),
                "--artefact-root".to_owned(),
                settings.artefact_root.clone(),
            ]);
            volumes.extend(settings.artefacts.as_ref().map(|artefacts| ClaimMount {
                claim: artefacts.claim.clone(),
                mount_path: adapter,
                sub_path: Some(format!("{earlier}/{}", ArtefactKind::Adapter.directory())),
                read_only: true,
            }));
        }
        let labels = [
            label(BOOKING_LABEL, plan.booking.id.as_uuid().to_string())?,
            label(USER_LABEL, plan.owner.as_uuid().to_string())?,
            label(RUN_LABEL, plan.run.to_string())?,
        ]
        .into_iter()
        .fold(Labels::new(), |labels, (key, value)| {
            labels.with(key, value)
        });
        Ok(Self {
            workload: WorkloadSpec {
                namespace: settings.namespace.clone(),
                name: plan.run.workload_name()?,
                kind: WorkloadKind::BatchJob,
                image: settings.image.clone(),
                command,
                labels,
                gpu: Some(GpuRequest {
                    resource: plan.booking.slice.resource.clone(),
                    count: NonZeroU32::MIN,
                }),
                pinned_node: Some(plan.booking.slice.device.node.clone()),
                memory_mib: settings.memory_mib,
                env,
                volumes,
                deadline: Some(booked_deadline(plan)),
            },
        })
    }

    pub(crate) fn workload(&self) -> &WorkloadSpec {
        &self.workload
    }

    pub(crate) fn manifest(&self) -> JobManifest {
        manifest_of(&self.workload)
    }
}

fn booked_deadline(plan: &RunPlan<'_>) -> Duration {
    let left = (plan.booking.ends_at - plan.now).whole_seconds();
    Duration::from_secs(u64::try_from(left).unwrap_or(0)) + plan.stop_grace
}

pub(crate) fn manifest_of(spec: &WorkloadSpec) -> JobManifest {
    let labels: BTreeMap<String, String> = spec
        .labels
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
    let memory = format!("{}Mi", spec.memory_mib);
    let mut limits = BTreeMap::from([(MEMORY.to_owned(), memory.clone())]);
    if let Some(gpu) = &spec.gpu {
        limits.insert(gpu.resource.to_string(), gpu.count.to_string());
    }
    JobManifest {
        api_version: "batch/v1",
        kind: "Job",
        metadata: Metadata {
            name: Some(spec.name.to_string()),
            namespace: Some(spec.namespace.to_string()),
            labels: labels.clone(),
        },
        spec: JobSpec {
            backoff_limit: 0,
            active_deadline_seconds: spec.deadline.map(|deadline| deadline.as_secs()),
            template: PodTemplate {
                metadata: Metadata {
                    name: None,
                    namespace: None,
                    labels,
                },
                spec: PodSpec {
                    restart_policy: "Never",
                    automount_service_account_token: false,
                    security_context: PodSecurityContext {
                        run_as_non_root: true,
                        seccomp_profile: SeccompProfile {
                            kind: "RuntimeDefault",
                        },
                        fs_group: IMAGE_GROUP,
                        fs_group_change_policy: "OnRootMismatch",
                    },
                    volumes: spec
                        .volumes
                        .iter()
                        .enumerate()
                        .map(|(index, mount)| Volume {
                            name: format!("{VOLUME_PREFIX}{index}"),
                            persistent_volume_claim: ClaimSource {
                                claim_name: mount.claim.to_string(),
                                read_only: mount.read_only,
                            },
                        })
                        .collect(),
                    affinity: spec.pinned_node.as_ref().map(|node| Affinity {
                        node_affinity: NodeAffinity {
                            required_during_scheduling_ignored_during_execution: NodeSelector {
                                node_selector_terms: vec![NodeSelectorTerm {
                                    match_fields: vec![SelectorRequirement {
                                        key: NODE_NAME_FIELD,
                                        operator: "In",
                                        values: vec![node.to_string()],
                                    }],
                                }],
                            },
                        },
                    }),
                    containers: vec![Container {
                        name: CONTAINER,
                        image: spec.image.to_string(),
                        command: spec.command.clone(),
                        env: spec
                            .env
                            .iter()
                            .map(|(name, value)| EnvVar {
                                name: name.clone(),
                                value: value.clone(),
                            })
                            .collect(),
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
                        resources: Resources {
                            limits,
                            requests: BTreeMap::from([(MEMORY.to_owned(), memory)]),
                        },
                        security_context: ContainerSecurityContext {
                            privileged: false,
                            allow_privilege_escalation: false,
                            capabilities: Capabilities { drop: ["ALL"] },
                        },
                    }],
                },
            },
        },
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JobManifest {
    api_version: &'static str,
    kind: &'static str,
    metadata: Metadata,
    spec: JobSpec,
}

#[derive(Serialize)]
struct Metadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    namespace: Option<String>,
    labels: BTreeMap<String, String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JobSpec {
    backoff_limit: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    active_deadline_seconds: Option<u64>,
    template: PodTemplate,
}

#[derive(Serialize)]
struct PodTemplate {
    metadata: Metadata,
    spec: PodSpec,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PodSpec {
    restart_policy: &'static str,
    automount_service_account_token: bool,
    security_context: PodSecurityContext,
    #[serde(skip_serializing_if = "Option::is_none")]
    affinity: Option<Affinity>,
    volumes: Vec<Volume>,
    containers: Vec<Container>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PodSecurityContext {
    run_as_non_root: bool,
    seccomp_profile: SeccompProfile,
    fs_group: u32,
    fs_group_change_policy: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Volume {
    name: String,
    persistent_volume_claim: ClaimSource,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClaimSource {
    claim_name: String,
    read_only: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VolumeMount {
    name: String,
    mount_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub_path: Option<String>,
    read_only: bool,
}

#[derive(Serialize)]
struct EnvVar {
    name: String,
    value: String,
}

#[derive(Serialize)]
struct SeccompProfile {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Affinity {
    node_affinity: NodeAffinity,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NodeAffinity {
    required_during_scheduling_ignored_during_execution: NodeSelector,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NodeSelector {
    node_selector_terms: Vec<NodeSelectorTerm>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NodeSelectorTerm {
    match_fields: Vec<SelectorRequirement>,
}

#[derive(Serialize)]
struct SelectorRequirement {
    key: &'static str,
    operator: &'static str,
    values: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Container {
    name: &'static str,
    image: String,
    command: Vec<String>,
    env: Vec<EnvVar>,
    volume_mounts: Vec<VolumeMount>,
    resources: Resources,
    security_context: ContainerSecurityContext,
}

#[derive(Serialize)]
struct Resources {
    limits: BTreeMap<String, String>,
    requests: BTreeMap<String, String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ContainerSecurityContext {
    privileged: bool,
    allow_privilege_escalation: bool,
    capabilities: Capabilities,
}

#[derive(Serialize)]
struct Capabilities {
    drop: [&'static str; 1],
}
