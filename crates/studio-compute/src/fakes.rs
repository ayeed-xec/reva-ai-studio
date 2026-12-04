use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use studio_ports::fakes::Faults;

use crate::labels::Labels;
use crate::names::{Namespace, WorkloadName};
use crate::node::GpuNode;
use crate::provider::{ComputeError, ComputeProvider};
use crate::workload::{Workload, WorkloadPhase, WorkloadSpec};

pub struct InMemoryCompute {
    namespaces: BTreeSet<Namespace>,
    nodes: Vec<GpuNode>,
    cluster: Mutex<Cluster>,
    faults: Faults<ComputeError>,
}

#[derive(Default)]
struct Cluster {
    workloads: BTreeMap<(Namespace, WorkloadName), Workload>,
    deletions: Vec<Deletion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deletion {
    pub namespace: Namespace,
    pub name: WorkloadName,
    pub grace: Duration,
}

impl InMemoryCompute {
    #[must_use]
    pub fn new(namespaces: impl IntoIterator<Item = Namespace>) -> Self {
        Self {
            namespaces: namespaces.into_iter().collect(),
            nodes: Vec::new(),
            cluster: Mutex::new(Cluster::default()),
            faults: Faults::new(),
        }
    }

    #[must_use]
    pub fn with_node(mut self, node: GpuNode) -> Self {
        self.nodes.push(node);
        self
    }

    pub fn set_phase(
        &self,
        namespace: &Namespace,
        name: &WorkloadName,
        phase: WorkloadPhase,
    ) -> bool {
        self.lock()
            .workloads
            .get_mut(&(namespace.clone(), name.clone()))
            .map(|workload| workload.phase = phase)
            .is_some()
    }

    pub fn set_address(&self, namespace: &Namespace, name: &WorkloadName, address: &str) -> bool {
        self.lock()
            .workloads
            .get_mut(&(namespace.clone(), name.clone()))
            .map(|workload| workload.address = Some(address.to_owned()))
            .is_some()
    }

    pub fn finish(
        &self,
        namespace: &Namespace,
        name: &WorkloadName,
        phase: WorkloadPhase,
        report: &str,
    ) -> bool {
        self.lock()
            .workloads
            .get_mut(&(namespace.clone(), name.clone()))
            .map(|workload| {
                workload.phase = phase;
                workload.report = Some(report.to_owned());
            })
            .is_some()
    }

    #[must_use]
    pub fn deletions(&self) -> Vec<Deletion> {
        self.lock().deletions.clone()
    }

    #[must_use]
    pub fn faults(&self) -> &Faults<ComputeError> {
        &self.faults
    }

    fn admit(&self, namespace: &Namespace) -> Result<(), ComputeError> {
        if self.namespaces.contains(namespace) {
            Ok(())
        } else {
            Err(ComputeError::NamespaceNotAllowed(namespace.clone()))
        }
    }

    fn lock(&self) -> MutexGuard<'_, Cluster> {
        self.cluster.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl ComputeProvider for InMemoryCompute {
    async fn gpu_nodes(&self) -> Result<Vec<GpuNode>, ComputeError> {
        self.faults.admit().await?;
        Ok(self.nodes.clone())
    }

    async fn create_workload(&self, spec: &WorkloadSpec) -> Result<Workload, ComputeError> {
        self.faults.admit().await?;
        self.admit(&spec.namespace)?;
        let mut cluster = self.lock();
        let key = (spec.namespace.clone(), spec.name.clone());
        if cluster.workloads.contains_key(&key) {
            return Err(ComputeError::AlreadyExists {
                namespace: spec.namespace.clone(),
                name: spec.name.clone(),
            });
        }
        let workload = Workload {
            spec: spec.clone(),
            phase: WorkloadPhase::Pending,
            scheduled_on: spec.pinned_node.clone(),
            report: None,
            address: None,
        };
        cluster.workloads.insert(key, workload.clone());
        Ok(workload)
    }

    async fn workload(
        &self,
        namespace: &Namespace,
        name: &WorkloadName,
    ) -> Result<Option<Workload>, ComputeError> {
        self.faults.admit().await?;
        self.admit(namespace)?;
        Ok(self
            .lock()
            .workloads
            .get(&(namespace.clone(), name.clone()))
            .cloned())
    }

    async fn delete_workload(
        &self,
        namespace: &Namespace,
        name: &WorkloadName,
        grace: Duration,
    ) -> Result<(), ComputeError> {
        self.faults.admit().await?;
        self.admit(namespace)?;
        let mut cluster = self.lock();
        if cluster
            .workloads
            .remove(&(namespace.clone(), name.clone()))
            .is_some()
        {
            cluster.deletions.push(Deletion {
                namespace: namespace.clone(),
                name: name.clone(),
                grace,
            });
        }
        Ok(())
    }

    async fn list_workloads(
        &self,
        namespace: &Namespace,
        matching: &Labels,
    ) -> Result<Vec<Workload>, ComputeError> {
        self.faults.admit().await?;
        self.admit(namespace)?;
        Ok(self
            .lock()
            .workloads
            .values()
            .filter(|workload| {
                workload.spec.namespace == *namespace && workload.spec.labels.includes(matching)
            })
            .cloned()
            .collect())
    }
}
