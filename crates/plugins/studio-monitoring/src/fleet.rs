use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use futures::future::join_all;
use studio_compute::labels::Labels;
use studio_compute::names::Namespace;
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::Workload;
use studio_ports::gpu::GpuDevice;
use studio_ports::inference::{InferenceBackend, ModelId, ModelKind, Tier};
use studio_ports::metrics::{
    ClusterMetric, ClusterSnapshot, GpuMetric, GpuReading, MetricsError, MetricsSource,
    PodGpuMemory, Point, RangeQuery, Reading, ServingMetric,
};

use crate::cluster_alerts::{ClusterAlert, ClusterAlerts, worth_showing};
use crate::domain::{self, Observation, Rule};
use crate::occupant::ServedModels;

const BOOKING_LABEL: &str = "studio.reva.edu.in/booking";
const USER_LABEL: &str = "studio.reva.edu.in/user";
const TIERS: [Tier; 2] = [Tier::Student, Tier::Researcher];
const NO_CLUSTER: &str = "Workload placement needs the cluster connection, which is not set up in the server configuration file (ask IT to change it). GPU readings still come from Prometheus.";

#[derive(Clone)]
pub(crate) struct Fleet {
    metrics: Arc<dyn MetricsSource>,
    inference: Arc<dyn InferenceBackend>,
    devices: Arc<[GpuDevice]>,
    shares: Arc<BTreeMap<GpuDevice, String>>,
    cluster: Option<Arc<Cluster>>,
    alerts: Option<Arc<dyn ClusterAlerts>>,
}

struct Cluster {
    compute: Arc<dyn ComputeProvider>,
    namespaces: Vec<Namespace>,
}

pub(crate) struct Partial<T> {
    pub(crate) found: Vec<T>,
    pub(crate) problem: Option<String>,
}

pub(crate) struct ServedModel {
    pub(crate) tier: Tier,
    pub(crate) model: ModelId,
}

pub(crate) struct ServingReadings {
    pub(crate) served: ServedModel,
    pub(crate) first_token_p50: Reading,
    pub(crate) first_token_p95: Reading,
    pub(crate) request_p95: Reading,
    pub(crate) running: Reading,
    pub(crate) waiting: Reading,
    pub(crate) tokens_per_second: Reading,
}

pub(crate) struct PlacedWorkload {
    pub(crate) booking: String,
    pub(crate) user: Option<String>,
    pub(crate) workload: Workload,
}

pub(crate) struct UnitHistory {
    pub(crate) device: GpuDevice,
    pub(crate) utilisation: Vec<Point>,
    pub(crate) memory_used: Vec<Point>,
    pub(crate) temperature: Vec<Point>,
    pub(crate) power: Vec<Point>,
}

pub(crate) struct ClusterHistory {
    pub(crate) gpu_memory_used: Vec<Point>,
    pub(crate) gpu_memory_total: Vec<Point>,
    pub(crate) gpu_node_memory_used: Vec<Point>,
    pub(crate) cpu_busy: Vec<Point>,
}

pub(crate) struct Checked {
    pub(crate) rules: Vec<Rule>,
    pub(crate) observations: Vec<Observation>,
}

impl Fleet {
    pub(crate) fn new(
        metrics: Arc<dyn MetricsSource>,
        inference: Arc<dyn InferenceBackend>,
        devices: Vec<GpuDevice>,
    ) -> Self {
        Self {
            metrics,
            inference,
            devices: devices.into(),
            shares: Arc::new(BTreeMap::new()),
            cluster: None,
            alerts: None,
        }
    }

    pub(crate) fn with_shares(self, shares: Vec<(GpuDevice, String)>) -> Self {
        Self {
            shares: Arc::new(shares.into_iter().collect()),
            ..self
        }
    }

    pub(crate) fn with_alerts(self, alerts: Arc<dyn ClusterAlerts>) -> Self {
        Self {
            alerts: Some(alerts),
            ..self
        }
    }

    pub(crate) async fn cluster_alerts(&self) -> Partial<ClusterAlert> {
        let Some(source) = &self.alerts else {
            return Partial {
                found: Vec::new(),
                problem: None,
            };
        };
        match source.firing().await {
            Ok(alerts) => Partial {
                found: alerts.into_iter().filter(worth_showing).collect(),
                problem: None,
            },
            Err(error) => {
                tracing::warn!(%error, "the cluster alerts could not be read");
                Partial {
                    found: Vec::new(),
                    problem: Some(
                        "The cluster's own alerts could not be read, so only the studio's alerts are listed."
                            .to_owned(),
                    ),
                }
            }
        }
    }

    pub(crate) fn shares(&self) -> &BTreeMap<GpuDevice, String> {
        &self.shares
    }

    pub(crate) fn with_cluster(
        self,
        compute: Arc<dyn ComputeProvider>,
        namespaces: Vec<Namespace>,
    ) -> Self {
        Self {
            cluster: Some(Arc::new(Cluster {
                compute,
                namespaces,
            })),
            ..self
        }
    }

    pub(crate) fn devices(&self) -> &[GpuDevice] {
        &self.devices
    }

    pub(crate) async fn live_devices(&self) -> Vec<GpuDevice> {
        let live: Vec<GpuDevice> = self
            .metrics
            .cluster_now()
            .await
            .map(|snapshot| snapshot.gpus.into_iter().map(|unit| unit.device).collect())
            .unwrap_or_default();
        crate::overview::current(&live, &self.devices)
    }

    pub(crate) async fn gpu_now(
        &self,
        metric: GpuMetric,
        devices: &[GpuDevice],
    ) -> Result<Vec<GpuReading>, MetricsError> {
        self.metrics.gpu_now(metric, devices).await
    }

    pub(crate) async fn gpu_memory_by_pod(
        &self,
        window: std::time::Duration,
    ) -> Result<Vec<PodGpuMemory>, MetricsError> {
        self.metrics.gpu_memory_by_pod(window).await
    }

    pub(crate) async fn cluster_now(&self) -> Result<ClusterSnapshot, MetricsError> {
        self.metrics.cluster_now().await
    }

    pub(crate) async fn served_by_tier(&self) -> ServedModels {
        let answers = join_all(TIERS.map(|tier| self.inference.models(tier))).await;
        let mut served = ServedModels::default();
        for (tier, answer) in TIERS.into_iter().zip(answers) {
            for model in answer.unwrap_or_default() {
                served.add(tier, model.kind, model.id.to_string());
            }
        }
        served
    }

    pub(crate) async fn cluster_history(
        &self,
        query: &RangeQuery,
    ) -> (ClusterHistory, Option<String>) {
        let read = |metric| self.metrics.cluster_range(metric, query);
        let (used, installed, host, cpu) = futures::join!(
            read(ClusterMetric::GpuMemoryUsed),
            read(ClusterMetric::GpuMemoryTotal),
            read(ClusterMetric::GpuNodeMemoryUsed),
            read(ClusterMetric::CpuBusy),
        );
        let problem = [&used, &installed, &host, &cpu]
            .into_iter()
            .find_map(|answer| answer.as_ref().err().map(ToString::to_string));
        let history = ClusterHistory {
            gpu_memory_used: used.unwrap_or_default(),
            gpu_memory_total: installed.unwrap_or_default(),
            gpu_node_memory_used: host.unwrap_or_default(),
            cpu_busy: cpu.unwrap_or_default(),
        };
        (history, problem)
    }

    pub(crate) async fn history(&self, query: &RangeQuery) -> Partial<UnitHistory> {
        let devices = self.live_devices().await;
        let units = join_all(devices.iter().map(|device| async move {
            let read = |metric| self.metrics.gpu_range(metric, device, query);
            let (utilisation, memory, temperature, power) = futures::join!(
                read(GpuMetric::Utilisation),
                read(GpuMetric::MemoryUsed),
                read(GpuMetric::Temperature),
                read(GpuMetric::Power),
            );
            let problem = [&utilisation, &memory, &temperature, &power]
                .into_iter()
                .find_map(|answer| answer.as_ref().err().map(ToString::to_string));
            let history = UnitHistory {
                device: device.clone(),
                utilisation: utilisation.unwrap_or_default(),
                memory_used: memory.unwrap_or_default(),
                temperature: temperature.unwrap_or_default(),
                power: power.unwrap_or_default(),
            };
            (history, problem)
        }))
        .await;
        let mut board = Partial::empty();
        for (history, problem) in units {
            board.found.push(history);
            if let Some(problem) = problem {
                board.note(problem);
            }
        }
        board
    }

    pub(crate) async fn serving(&self) -> Partial<ServingReadings> {
        let served = self.served_models().await;
        let readings = join_all(
            served
                .found
                .into_iter()
                .map(|served| self.serving_of(served)),
        )
        .await;
        let mut board = Partial {
            found: Vec::with_capacity(readings.len()),
            problem: served.problem,
        };
        for (readings, problem) in readings {
            board.found.push(readings);
            if let Some(problem) = problem {
                board.note(problem);
            }
        }
        board
    }

    pub(crate) async fn workloads(&self) -> Partial<PlacedWorkload> {
        let Some(cluster) = &self.cluster else {
            return Partial {
                found: Vec::new(),
                problem: Some(NO_CLUSTER.to_owned()),
            };
        };
        let everything = Labels::new();
        let answers = join_all(
            cluster
                .namespaces
                .iter()
                .map(|namespace| cluster.compute.list_workloads(namespace, &everything)),
        )
        .await;
        let mut placed = Partial::empty();
        for answer in answers {
            match answer {
                Ok(workloads) => placed
                    .found
                    .extend(workloads.into_iter().filter_map(placed_workload)),
                Err(error) => placed.note(error.to_string()),
            }
        }
        placed
    }

    pub(crate) async fn observations(&self) -> Checked {
        let devices = self.live_devices().await;
        let (temperatures, latencies) = futures::join!(
            self.gpu_now(GpuMetric::Temperature, &devices),
            self.first_token_latencies()
        );
        let mut checked = Checked {
            rules: Vec::new(),
            observations: Vec::new(),
        };
        if let Ok(readings) = temperatures {
            checked.rules.push(Rule::GpuTemperature);
            checked.observations.extend(
                domain::hottest_gpus(&readings)
                    .into_iter()
                    .map(|(subject, reading)| {
                        Observation::of(Rule::GpuTemperature, subject, reading)
                    }),
            );
        }
        if latencies.problem.is_none() {
            checked.rules.push(Rule::FirstTokenLatency);
        }
        checked.observations.extend(latencies.found);
        checked
    }

    async fn served_models(&self) -> Partial<ServedModel> {
        let answers = join_all(TIERS.map(|tier| self.inference.models(tier))).await;
        let mut served = Partial::empty();
        for (tier, answer) in TIERS.into_iter().zip(answers) {
            match answer {
                Ok(models) => served.found.extend(
                    models
                        .into_iter()
                        .filter(|model| model.kind == ModelKind::Chat)
                        .map(|model| ServedModel {
                            tier,
                            model: model.id,
                        }),
                ),
                Err(error) => served.note(error.to_string()),
            }
        }
        served
    }

    async fn first_token_latencies(&self) -> Partial<Observation> {
        let served = self.served_models().await;
        let models: BTreeSet<ModelId> = served
            .found
            .into_iter()
            .map(|served| served.model)
            .collect();
        let answers = join_all(models.iter().map(|model| {
            self.metrics
                .serving_now(ServingMetric::TimeToFirstTokenP95, model)
        }))
        .await;
        let mut latencies = Partial {
            found: Vec::new(),
            problem: served.problem,
        };
        for (model, answer) in models.into_iter().zip(answers) {
            match answer {
                Ok(reading) => latencies.found.push(Observation::of(
                    Rule::FirstTokenLatency,
                    model.to_string(),
                    reading,
                )),
                Err(error) => latencies.note(error.to_string()),
            }
        }
        latencies
    }

    async fn serving_of(&self, served: ServedModel) -> (ServingReadings, Option<String>) {
        let read = |metric| self.metrics.serving_now(metric, &served.model);
        let answers = futures::join!(
            read(ServingMetric::TimeToFirstTokenP50),
            read(ServingMetric::TimeToFirstTokenP95),
            read(ServingMetric::RequestLatencyP95),
            read(ServingMetric::RequestsRunning),
            read(ServingMetric::RequestsWaiting),
            read(ServingMetric::GenerationTokensPerSecond),
        );
        let answers: [Result<Reading, MetricsError>; 6] = answers.into();
        let problem = answers
            .iter()
            .find_map(|answer| answer.as_ref().err().map(ToString::to_string));
        let [
            first_token_p50,
            first_token_p95,
            request_p95,
            running,
            waiting,
            tokens_per_second,
        ] = answers.map(|answer| answer.unwrap_or(Reading::NoData));
        let readings = ServingReadings {
            served,
            first_token_p50,
            first_token_p95,
            request_p95,
            running,
            waiting,
            tokens_per_second,
        };
        (readings, problem)
    }
}

impl<T> Partial<T> {
    fn empty() -> Self {
        Self {
            found: Vec::new(),
            problem: None,
        }
    }

    fn note(&mut self, problem: String) {
        self.problem.get_or_insert(problem);
    }
}

fn placed_workload(workload: Workload) -> Option<PlacedWorkload> {
    let label = |wanted: &str| {
        workload
            .spec
            .labels
            .iter()
            .find(|(key, _)| key.as_str() == wanted)
            .map(|(_, value)| value.to_string())
    };
    let booking = label(BOOKING_LABEL)?;
    let user = label(USER_LABEL);
    Some(PlacedWorkload {
        booking,
        user,
        workload,
    })
}
