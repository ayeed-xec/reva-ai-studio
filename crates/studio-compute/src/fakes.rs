use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use studio_ports::fakes::Faults;

use studio_ports::gpu::NodeName;

use crate::cards::{CardOps, LayoutRun};
use crate::finetune::{FinetuneSettings, FinetuneSpace, HomeClaim, SessionPod};
use crate::labels::Labels;
use crate::names::{Namespace, WorkloadName};
use crate::node::{GpuNode, GpuReading, UnreadNamespace};
use crate::provider::{ComputeError, ComputeProvider};
use crate::workload::{Workload, WorkloadPhase, WorkloadSpec};

pub struct InMemoryCompute {
    namespaces: BTreeSet<Namespace>,
    nodes: Mutex<Vec<GpuNode>>,
    cluster: Mutex<Cluster>,
    faults: Faults<ComputeError>,
}

#[derive(Default)]
struct Cluster {
    workloads: BTreeMap<(Namespace, WorkloadName), Workload>,
    deletions: Vec<Deletion>,
    new_phase: Option<WorkloadPhase>,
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
            nodes: Mutex::new(Vec::new()),
            cluster: Mutex::new(Cluster::default()),
            faults: Faults::new(),
        }
    }

    #[must_use]
    pub fn with_node(mut self, node: GpuNode) -> Self {
        self.nodes
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .push(node);
        self
    }

    pub fn set_in_use(&self, node: &str, resource: &str, in_use: u32) {
        for gpu in self
            .nodes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter_mut()
            .filter(|found| found.name.as_str() == node)
            .flat_map(|found| found.gpus.iter_mut())
            .filter(|gpu| gpu.resource.as_str() == resource)
        {
            gpu.in_use = in_use;
        }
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

    pub fn start_new_workloads_as(&self, phase: WorkloadPhase) {
        self.lock().new_phase = Some(phase);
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
    async fn gpu_nodes(&self, namespaces: &[Namespace]) -> Result<GpuReading, ComputeError> {
        self.faults.admit().await?;
        Ok(GpuReading {
            nodes: self
                .nodes
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
            unread: namespaces
                .iter()
                .filter(|namespace| !self.namespaces.contains(*namespace))
                .map(|namespace| UnreadNamespace {
                    namespace: namespace.clone(),
                    reason: ComputeError::Forbidden {
                        verb: "list".to_owned(),
                        resource: "pods".to_owned(),
                        scope: format!("namespace `{namespace}`"),
                    }
                    .to_string(),
                })
                .collect(),
        })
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
            phase: cluster.new_phase.clone().unwrap_or(WorkloadPhase::Pending),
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

#[derive(Default)]
struct Space {
    settings: FinetuneSettings,
    pods: BTreeMap<String, SessionPod>,
    claims: BTreeSet<String>,
    homes: Vec<HomeClaim>,
    started: Vec<(String, String)>,
    stopped: Vec<String>,
    logs: BTreeMap<String, String>,
    phases: BTreeMap<String, WorkloadPhase>,
}

impl Space {
    fn start(&mut self, name: &str, manifest: &str) {
        let space = self;
        let claims = manifest
            .split(|character: char| character.is_whitespace() || character == '"')
            .filter(|word| {
                space.claims.contains(*word)
                    || space
                        .settings
                        .offload_slots()
                        .iter()
                        .any(|slot| slot == word)
            })
            .map(str::to_owned)
            .collect();
        space.pods.insert(
            name.to_owned(),
            SessionPod {
                name: name.to_owned(),
                claims,
                finished: false,
                stopping: false,
            },
        );
        space.started.push((name.to_owned(), manifest.to_owned()));
    }
}

#[derive(Default)]
pub struct InMemoryFinetune {
    space: Mutex<Space>,
    faults: Faults<ComputeError>,
}

impl InMemoryFinetune {
    #[must_use]
    pub fn new(settings: FinetuneSettings) -> Self {
        Self {
            space: Mutex::new(Space {
                settings,
                ..Space::default()
            }),
            faults: Faults::new(),
        }
    }

    pub fn add_claim(&self, name: &str) {
        self.lock().claims.insert(name.to_owned());
    }

    pub fn add_pod(&self, pod: SessionPod) {
        self.lock().pods.insert(pod.name.clone(), pod);
    }

    pub fn finish_pod(&self, name: &str) -> bool {
        self.lock()
            .pods
            .get_mut(name)
            .map(|pod| pod.finished = true)
            .is_some()
    }

    pub fn set_job_phase(&self, job: &str, phase: WorkloadPhase) {
        let mut space = self.lock();
        if let Some(pod) = space.pods.get_mut(job) {
            pod.finished = matches!(phase, WorkloadPhase::Succeeded | WorkloadPhase::Failed(_));
        }
        space.phases.insert(job.to_owned(), phase);
    }

    pub fn set_log(&self, job: &str, log: &str) {
        self.lock().logs.insert(job.to_owned(), log.to_owned());
    }

    #[must_use]
    pub fn pods(&self) -> Vec<SessionPod> {
        self.lock().pods.values().cloned().collect()
    }

    #[must_use]
    pub fn homes(&self) -> Vec<HomeClaim> {
        self.lock().homes.clone()
    }

    #[must_use]
    pub fn started(&self) -> Vec<(String, String)> {
        self.lock().started.clone()
    }

    #[must_use]
    pub fn stopped(&self) -> Vec<String> {
        self.lock().stopped.clone()
    }

    #[must_use]
    pub fn faults(&self) -> &Faults<ComputeError> {
        &self.faults
    }

    fn lock(&self) -> MutexGuard<'_, Space> {
        self.space.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl FinetuneSpace for InMemoryFinetune {
    async fn settings(&self) -> Result<FinetuneSettings, ComputeError> {
        self.faults.admit().await?;
        Ok(self.lock().settings.clone())
    }

    async fn session_pods(&self) -> Result<Vec<SessionPod>, ComputeError> {
        self.faults.admit().await?;
        Ok(self.pods())
    }

    async fn has_claim(&self, name: &str) -> Result<bool, ComputeError> {
        self.faults.admit().await?;
        Ok(self.lock().claims.contains(name))
    }

    async fn create_home(&self, home: &HomeClaim) -> Result<(), ComputeError> {
        self.faults.admit().await?;
        let mut space = self.lock();
        space.claims.insert(home.name.clone());
        space.homes.push(home.clone());
        Ok(())
    }

    async fn start_pod(&self, name: &str, manifest: &str) -> Result<(), ComputeError> {
        self.faults.admit().await?;
        self.lock().start(name, manifest);
        Ok(())
    }

    async fn start_job(&self, name: &str, manifest: &str) -> Result<(), ComputeError> {
        self.faults.admit().await?;
        self.lock().start(name, manifest);
        Ok(())
    }

    async fn job(&self, name: &str) -> Result<Option<WorkloadPhase>, ComputeError> {
        self.faults.admit().await?;
        let space = self.lock();
        Ok(space.pods.contains_key(name).then(|| {
            space
                .phases
                .get(name)
                .cloned()
                .unwrap_or(WorkloadPhase::Pending)
        }))
    }

    async fn stop_job(&self, name: &str, grace: Duration) -> Result<(), ComputeError> {
        self.stop_pod(name, grace).await
    }

    async fn job_log(&self, name: &str, _tail_lines: u32) -> Result<Option<String>, ComputeError> {
        self.faults.admit().await?;
        Ok(self.lock().logs.get(name).cloned())
    }

    async fn stop_pod(&self, name: &str, _grace: Duration) -> Result<(), ComputeError> {
        self.faults.admit().await?;
        let mut space = self.lock();
        if space.pods.remove(name).is_some() {
            space.stopped.push(name.to_owned());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardCall {
    Scale { engine: String, replicas: u32 },
    Layout { node: String, layout: String },
    RestartExporter { node: String },
}

#[derive(Default)]
struct Cards {
    engine_pods: BTreeMap<String, u32>,
    runs: BTreeMap<String, LayoutRun>,
    finish_runs_as: Option<LayoutRun>,
    calls: Vec<CardCall>,
}

#[derive(Default)]
pub struct InMemoryCards {
    cards: Mutex<Cards>,
    faults: Faults<ComputeError>,
}

impl InMemoryCards {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_engine_pods(&self, engine: &str, pods: u32) {
        self.lock().engine_pods.insert(engine.to_owned(), pods);
    }

    pub fn finish_layouts_as(&self, run: Option<LayoutRun>) {
        let mut cards = self.lock();
        cards.finish_runs_as = run;
        if let Some(run) = run {
            for state in cards.runs.values_mut() {
                *state = run;
            }
        }
    }

    pub fn calls(&self) -> Vec<CardCall> {
        self.lock().calls.clone()
    }

    pub fn faults(&self) -> &Faults<ComputeError> {
        &self.faults
    }

    fn lock(&self) -> MutexGuard<'_, Cards> {
        self.cards.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl CardOps for InMemoryCards {
    async fn scale_engine(&self, engine: &str, replicas: u32) -> Result<(), ComputeError> {
        self.faults.admit().await?;
        let mut cards = self.lock();
        cards.calls.push(CardCall::Scale {
            engine: engine.to_owned(),
            replicas,
        });
        if replicas > 0 {
            cards.engine_pods.insert(engine.to_owned(), replicas);
        }
        Ok(())
    }

    async fn engine_pods(&self, engine: &str) -> Result<u32, ComputeError> {
        self.faults.admit().await?;
        Ok(self.lock().engine_pods.get(engine).copied().unwrap_or(1))
    }

    async fn write_layout(&self, node: &NodeName, layout: &str) -> Result<(), ComputeError> {
        self.faults.admit().await?;
        let mut cards = self.lock();
        cards.calls.push(CardCall::Layout {
            node: node.as_str().to_owned(),
            layout: layout.to_owned(),
        });
        let run = cards.finish_runs_as.unwrap_or(LayoutRun::Running);
        cards.runs.insert(node.as_str().to_owned(), run);
        Ok(())
    }

    async fn layout_run(&self, node: &NodeName) -> Result<Option<LayoutRun>, ComputeError> {
        self.faults.admit().await?;
        Ok(self.lock().runs.get(node.as_str()).copied())
    }

    async fn restart_exporter(&self, node: &NodeName) -> Result<(), ComputeError> {
        self.faults.admit().await?;
        self.lock().calls.push(CardCall::RestartExporter {
            node: node.as_str().to_owned(),
        });
        Ok(())
    }
}
