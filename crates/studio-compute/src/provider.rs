use std::time::Duration;

use async_trait::async_trait;
use thiserror::Error;

use crate::labels::Labels;
use crate::names::{Namespace, WorkloadName};
use crate::node::GpuReading;
use crate::workload::{Workload, WorkloadSpec};

#[async_trait]
pub trait ComputeProvider: Send + Sync {
    async fn gpu_nodes(&self, namespaces: &[Namespace]) -> Result<GpuReading, ComputeError>;

    async fn create_workload(&self, spec: &WorkloadSpec) -> Result<Workload, ComputeError>;

    async fn workload(
        &self,
        namespace: &Namespace,
        name: &WorkloadName,
    ) -> Result<Option<Workload>, ComputeError>;

    async fn delete_workload(
        &self,
        namespace: &Namespace,
        name: &WorkloadName,
        grace: Duration,
    ) -> Result<(), ComputeError>;

    async fn list_workloads(
        &self,
        namespace: &Namespace,
        matching: &Labels,
    ) -> Result<Vec<Workload>, ComputeError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ComputeError {
    #[error(
        "namespace `{0}` is not one REVA AI Studio is configured to use; add it to the cluster settings if it should be"
    )]
    NamespaceNotAllowed(Namespace),
    #[error("workload `{name}` already exists in namespace `{namespace}`")]
    AlreadyExists {
        namespace: Namespace,
        name: WorkloadName,
    },
    #[error(
        "the cluster refused REVA AI Studio's token; ask the cluster administrator to renew the service account token"
    )]
    Unauthenticated,
    #[error(
        "the service account may not {verb} {resource} in {scope}; ask the cluster administrator to grant that permission"
    )]
    Forbidden {
        verb: String,
        resource: String,
        scope: String,
    },
    #[error("the cluster refused the workload ({0})")]
    Rejected(String),
    #[error(
        "the cluster could not be reached ({0}); bookings stay recorded and starts are retried"
    )]
    Unavailable(String),
}
