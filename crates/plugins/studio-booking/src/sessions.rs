use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::time::Duration;

use studio_compute::labels::Labels;
use studio_compute::names::{
    ImageRef, LabelKey, LabelValue, Namespace, ResourceName, WorkloadName,
};
use studio_compute::node::GpuReading;
use studio_compute::provider::{ComputeError, ComputeProvider};
use studio_compute::workload::{GpuRequest, Workload, WorkloadKind, WorkloadPhase, WorkloadSpec};
use studio_plugin::UserId;
use studio_ports::gpu::NodeName;
use studio_ports::value::InvalidValue;

use crate::deadline::answer;
use crate::domain::names::BookingId;
use crate::domain::slice::{BOOKING_LABEL, Slice, USER_LABEL};

#[derive(Debug, Clone)]
pub struct SessionTemplate {
    pub namespace: Namespace,
    pub image: ImageRef,
    pub command: Vec<String>,
    pub memory_mib: NonZeroU32,
    pub stop_grace: Duration,
}

impl SessionTemplate {
    pub fn spec(
        &self,
        booking: BookingId,
        holder: UserId,
        slice: &Slice,
    ) -> Result<WorkloadSpec, InvalidValue> {
        self.spec_on(booking, holder, &slice.resource, &slice.node, Labels::new())
    }

    pub fn spec_on(
        &self,
        booking: BookingId,
        holder: UserId,
        resource: &ResourceName,
        node: &NodeName,
        labels: Labels,
    ) -> Result<WorkloadSpec, InvalidValue> {
        Ok(WorkloadSpec {
            namespace: self.namespace.clone(),
            name: workload_name(booking)?,
            kind: WorkloadKind::Session,
            image: self.image.clone(),
            command: self.command.clone(),
            labels: labels
                .with(
                    LabelKey::new(BOOKING_LABEL)?,
                    LabelValue::new(booking.to_string())?,
                )
                .with(
                    LabelKey::new(USER_LABEL)?,
                    LabelValue::new(holder.as_uuid().simple().to_string())?,
                ),
            gpu: Some(GpuRequest {
                resource: resource.clone(),
                count: NonZeroU32::MIN,
            }),
            pinned_node: Some(node.clone()),
            memory_mib: self.memory_mib,
            env: BTreeMap::new(),
            volumes: Vec::new(),
            deadline: None,
        })
    }
}

pub fn workload_name(booking: BookingId) -> Result<WorkloadName, InvalidValue> {
    WorkloadName::new(format!("booking-{booking}"))
}

pub async fn start(
    compute: &dyn ComputeProvider,
    spec: &WorkloadSpec,
) -> Result<WorkloadPhase, ComputeError> {
    let existing = answer(
        compute.workload(&spec.namespace, &spec.name),
        ComputeError::Unavailable,
    )
    .await?;
    match existing.map(|workload| workload.phase) {
        Some(WorkloadPhase::Succeeded | WorkloadPhase::Failed(_)) => {
            answer(
                compute.delete_workload(&spec.namespace, &spec.name, Duration::ZERO),
                ComputeError::Unavailable,
            )
            .await?;
        }
        Some(phase) => return Ok(phase),
        None => {}
    }
    match answer(compute.create_workload(spec), ComputeError::Unavailable).await {
        Ok(created) => Ok(created.phase),
        Err(ComputeError::AlreadyExists { .. }) => Ok(WorkloadPhase::Pending),
        Err(error) => Err(error),
    }
}

pub async fn stop(
    compute: &dyn ComputeProvider,
    template: &SessionTemplate,
    booking: BookingId,
) -> Result<(), ComputeError> {
    let name = workload_name(booking).map_err(|error| ComputeError::Rejected(error.to_string()))?;
    answer(
        compute.delete_workload(&template.namespace, &name, template.stop_grace),
        ComputeError::Unavailable,
    )
    .await
}

pub async fn stop_named(
    compute: &dyn ComputeProvider,
    template: &SessionTemplate,
    name: &WorkloadName,
) -> Result<(), ComputeError> {
    answer(
        compute.delete_workload(&template.namespace, name, template.stop_grace),
        ComputeError::Unavailable,
    )
    .await
}

pub async fn running(
    compute: &dyn ComputeProvider,
    namespace: &Namespace,
) -> Result<Vec<Workload>, ComputeError> {
    answer(
        compute.list_workloads(namespace, &Labels::new()),
        ComputeError::Unavailable,
    )
    .await
}

pub async fn nodes(
    compute: &dyn ComputeProvider,
    namespaces: &[Namespace],
) -> Result<GpuReading, ComputeError> {
    answer(compute.gpu_nodes(namespaces), ComputeError::Unavailable).await
}
