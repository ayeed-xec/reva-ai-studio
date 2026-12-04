use std::collections::BTreeSet;
use std::num::NonZeroU32;
use std::time::Duration;

use studio_compute::labels::Labels;
use studio_compute::names::{
    ClaimName, ImageRef, LabelKey, LabelValue, Namespace, ResourceName, WorkloadName,
};
use studio_compute::provider::ComputeError;
use studio_compute::workload::{
    ClaimMount, GpuRequest, Workload, WorkloadKind, WorkloadPhase, WorkloadSpec,
};
use studio_ports::gpu::NodeName;
use studio_ports::value::InvalidValue;
use thiserror::Error;

use super::manifest::{JOB_NAME, MANAGED_BY, MANAGER, MEMORY, NODE_NAME_FIELD};
use super::objects::{Container, Job, ObjectMeta, Pod, PodSpec, Quantities};
use super::quantity;

#[derive(Debug, Error)]
enum Unreadable {
    #[error("it has no container")]
    NoContainer,
    #[error("it has no memory limit")]
    NoMemoryLimit,
    #[error("its memory limit `{0}` is not a whole number of bytes")]
    Memory(String),
    #[error("it asks for `{count}` of {resource}, which is not a whole number")]
    GpuCount { resource: String, count: String },
    #[error(transparent)]
    Invalid(#[from] InvalidValue),
}

pub fn is_managed(metadata: &ObjectMeta) -> bool {
    metadata
        .labels
        .get(MANAGED_BY)
        .is_some_and(|manager| manager == MANAGER)
}

pub fn is_session(metadata: &ObjectMeta) -> bool {
    is_managed(metadata) && !metadata.labels.contains_key(JOB_NAME)
}

pub struct Reader<'a> {
    pub namespace: &'a Namespace,
    pub gpu_resources: &'a BTreeSet<ResourceName>,
}

impl Reader<'_> {
    pub fn session(&self, pod: &Pod) -> Result<Workload, ComputeError> {
        let spec = self
            .spec(
                WorkloadKind::Session,
                &pod.metadata,
                &pod.spec,
                pod.spec.active_deadline_seconds,
            )
            .map_err(|reason| self.unreadable("pod", &pod.metadata.name, &reason))?;
        Ok(Workload {
            spec,
            phase: pod_phase(pod),
            scheduled_on: node_of(pod),
            report: report_of(pod),
            address: pod.status.pod_ip.clone().filter(|ip| !ip.is_empty()),
        })
    }

    pub fn batch_job(&self, job: &Job, pods: &[Pod]) -> Result<Workload, ComputeError> {
        let spec = self
            .spec(
                WorkloadKind::BatchJob,
                &job.metadata,
                &job.spec.template.spec,
                job.spec.active_deadline_seconds,
            )
            .map_err(|reason| self.unreadable("job", &job.metadata.name, &reason))?;
        let own_pods = || {
            pods.iter().filter(|pod| {
                pod.metadata
                    .labels
                    .get(JOB_NAME)
                    .is_some_and(|name| *name == job.metadata.name)
            })
        };
        Ok(Workload {
            spec,
            phase: job_phase(job),
            scheduled_on: own_pods().find_map(node_of),
            report: own_pods().find_map(report_of),
            address: own_pods().find_map(|pod| pod.status.pod_ip.clone()),
        })
    }

    fn spec(
        &self,
        kind: WorkloadKind,
        metadata: &ObjectMeta,
        pod: &PodSpec,
        deadline_seconds: Option<u64>,
    ) -> Result<WorkloadSpec, Unreadable> {
        let container = pod.containers.first().ok_or(Unreadable::NoContainer)?;
        Ok(WorkloadSpec {
            namespace: self.namespace.clone(),
            name: WorkloadName::new(metadata.name.clone())?,
            kind,
            image: ImageRef::new(container.image.clone())?,
            command: container.command.clone(),
            labels: labels(metadata)?,
            gpu: self.gpu(&container.resources.limits)?,
            pinned_node: pinned_node(pod)?,
            memory_mib: memory(&container.resources.limits)?,
            env: container
                .env
                .iter()
                .filter_map(|variable| {
                    variable
                        .value
                        .clone()
                        .map(|value| (variable.name.clone(), value))
                })
                .collect(),
            volumes: claim_mounts(pod, container)?,
            deadline: deadline_seconds.map(Duration::from_secs),
        })
    }

    fn gpu(&self, limits: &Quantities) -> Result<Option<GpuRequest>, Unreadable> {
        self.gpu_resources
            .iter()
            .find_map(|resource| limits.get(resource.as_str()).map(|count| (resource, count)))
            .map(|(resource, count)| {
                quantity::count(count)
                    .and_then(NonZeroU32::new)
                    .map(|count| GpuRequest {
                        resource: resource.clone(),
                        count,
                    })
                    .ok_or_else(|| Unreadable::GpuCount {
                        resource: resource.to_string(),
                        count: count.clone(),
                    })
            })
            .transpose()
    }

    fn unreadable(&self, kind: &str, name: &str, reason: &Unreadable) -> ComputeError {
        ComputeError::Unavailable(format!(
            "{kind} `{name}` in namespace `{}` cannot be read: {reason}",
            self.namespace
        ))
    }
}

fn labels(metadata: &ObjectMeta) -> Result<Labels, InvalidValue> {
    metadata
        .labels
        .iter()
        .filter(|(key, _)| key.as_str() != MANAGED_BY)
        .try_fold(Labels::new(), |labels, (key, value)| {
            Ok(labels.with(LabelKey::new(key.clone())?, LabelValue::new(value.clone())?))
        })
}

fn claim_mounts(pod: &PodSpec, container: &Container) -> Result<Vec<ClaimMount>, InvalidValue> {
    container
        .volume_mounts
        .iter()
        .filter_map(|mount| {
            pod.volumes
                .iter()
                .find(|volume| volume.name == mount.name)
                .and_then(|volume| volume.persistent_volume_claim.as_ref())
                .map(|claim| {
                    Ok(ClaimMount {
                        claim: ClaimName::new(claim.claim_name.clone())?,
                        mount_path: mount.mount_path.clone(),
                        sub_path: mount.sub_path.clone(),
                        read_only: mount.read_only,
                    })
                })
        })
        .collect()
}

fn memory(limits: &Quantities) -> Result<NonZeroU32, Unreadable> {
    let limit = limits.get(MEMORY).ok_or(Unreadable::NoMemoryLimit)?;
    quantity::mebibytes(limit)
        .and_then(NonZeroU32::new)
        .ok_or_else(|| Unreadable::Memory(limit.clone()))
}

fn pinned_node(pod: &PodSpec) -> Result<Option<NodeName>, InvalidValue> {
    pod.affinity
        .iter()
        .flat_map(|affinity| {
            &affinity
                .node_affinity
                .required_during_scheduling_ignored_during_execution
                .node_selector_terms
        })
        .flat_map(|term| &term.match_fields)
        .find(|requirement| requirement.key == NODE_NAME_FIELD && requirement.operator == "In")
        .and_then(|requirement| requirement.values.first())
        .map(|node| NodeName::new(node.clone()))
        .transpose()
}

fn node_of(pod: &Pod) -> Option<NodeName> {
    pod.spec
        .node_name
        .as_ref()
        .and_then(|node| NodeName::new(node.clone()).ok())
}

fn report_of(pod: &Pod) -> Option<String> {
    pod.status
        .container_statuses
        .iter()
        .filter_map(|status| status.state.terminated.as_ref())
        .find_map(|terminated| terminated.message.clone())
        .filter(|message| !message.is_empty())
}

fn pod_phase(pod: &Pod) -> WorkloadPhase {
    if pod.metadata.deletion_timestamp.is_some() {
        return WorkloadPhase::Terminating;
    }
    let status = &pod.status;
    match status.phase.as_deref() {
        Some("Running") => WorkloadPhase::Running,
        Some("Succeeded") => WorkloadPhase::Succeeded,
        Some("Failed") => WorkloadPhase::Failed(explain(
            status.message.as_deref(),
            status.reason.as_deref(),
            "the pod failed",
        )),
        Some("Unknown") => {
            WorkloadPhase::Failed("the node running the pod stopped reporting its state".to_owned())
        }
        _ => WorkloadPhase::Pending,
    }
}

pub(crate) fn job_phase(job: &Job) -> WorkloadPhase {
    if job.metadata.deletion_timestamp.is_some() {
        return WorkloadPhase::Terminating;
    }
    let conditions = &job.status.conditions;
    if let Some(failed) = conditions
        .iter()
        .find(|condition| condition.holds("Failed"))
    {
        WorkloadPhase::Failed(explain(
            failed.message.as_deref(),
            failed.reason.as_deref(),
            "the job failed",
        ))
    } else if conditions
        .iter()
        .any(|condition| condition.holds("Complete"))
    {
        WorkloadPhase::Succeeded
    } else if job.status.ready > 0 {
        WorkloadPhase::Running
    } else {
        WorkloadPhase::Pending
    }
}

fn explain(message: Option<&str>, reason: Option<&str>, fallback: &str) -> String {
    message
        .or(reason)
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}
