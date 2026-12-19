use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_compute::workload::WorkloadPhase;
use studio_plugin::{Caller, PluginState, Problem};
use studio_ports::inference::Tier;
use studio_ports::metrics::{ClusterSnapshot, GpuMetric, GpuReading, MetricsError, Point, Reading};
use time::OffsetDateTime;

use crate::domain::{AlertId, Rule};
use crate::fleet::{Fleet, PlacedWorkload, ServingReadings};
use crate::history::{Range, Sample, with_gaps};
use crate::overview::{self, Overview};
use crate::service::{self, MonitoringError};
use crate::store::AlertRow;

#[derive(Serialize)]
pub(crate) struct GpuBoard {
    #[serde(with = "time::serde::rfc3339")]
    read_at: OffsetDateTime,
    problem: Option<String>,
    gpus: Vec<GpuCard>,
}

#[derive(Serialize)]
struct GpuCard {
    node: String,
    index: u32,
    mig_instance: Option<u32>,
    memory_used_bytes: Option<f64>,
    utilisation_percent: Option<f64>,
    temperature_celsius: Option<f64>,
    power_watts: Option<f64>,
}

#[derive(Deserialize)]
pub(crate) struct HistoryParams {
    range: Range,
}

#[derive(Serialize)]
pub(crate) struct HistoryBoard {
    range: Range,
    step_seconds: u64,
    #[serde(with = "time::serde::rfc3339")]
    start: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    end: OffsetDateTime,
    problem: Option<String>,
    units: Vec<UnitSeries>,
    cluster: ClusterSeries,
}

#[derive(Serialize)]
struct ClusterSeries {
    gpu_memory_used_bytes: Vec<Sample>,
    gpu_memory_total_bytes: Vec<Sample>,
    gpu_node_memory_used_bytes: Vec<Sample>,
    cpu_busy_percent: Vec<Sample>,
}

#[derive(Serialize)]
pub(crate) struct OverviewBoard {
    #[serde(with = "time::serde::rfc3339")]
    read_at: OffsetDateTime,
    problem: Option<String>,
    #[serde(flatten)]
    overview: Overview,
}

#[derive(Serialize)]
struct UnitSeries {
    node: String,
    index: u32,
    mig_instance: Option<u32>,
    utilisation_percent: Vec<Sample>,
    memory_used_bytes: Vec<Sample>,
    temperature_celsius: Vec<Sample>,
    power_watts: Vec<Sample>,
}

#[derive(Serialize)]
pub(crate) struct WorkloadBoard {
    problem: Option<String>,
    workloads: Vec<WorkloadCard>,
}

#[derive(Serialize)]
struct WorkloadCard {
    node: Option<String>,
    namespace: String,
    name: String,
    booking: String,
    user: Option<String>,
    phase: &'static str,
    failure: Option<String>,
    gpu_resource: Option<String>,
    gpu_count: Option<u32>,
}

#[derive(Serialize)]
pub(crate) struct ServingBoard {
    problem: Option<String>,
    models: Vec<ServingCard>,
}

#[derive(Serialize)]
struct ServingCard {
    model: String,
    tier: &'static str,
    first_token_p50_seconds: Option<f64>,
    first_token_p95_seconds: Option<f64>,
    request_p95_seconds: Option<f64>,
    requests_running: Option<f64>,
    requests_waiting: Option<f64>,
    tokens_per_second: Option<f64>,
}

#[derive(Serialize)]
pub(crate) struct AlertBoard {
    #[serde(with = "time::serde::rfc3339::option")]
    checked_at: Option<OffsetDateTime>,
    alerts: Vec<AlertCard>,
    cluster: Vec<ClusterAlertCard>,
    cluster_problem: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct ClusterAlertCard {
    name: String,
    severity: Option<String>,
    summary: Option<String>,
    since: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct AlertCard {
    id: AlertId,
    rule: Rule,
    subject: String,
    threshold: f64,
    latest_value: f64,
    peak_value: f64,
    #[serde(with = "time::serde::rfc3339")]
    fired_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    last_seen_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    acknowledged_at: Option<OffsetDateTime>,
}

pub(crate) async fn gpus(
    State(state): State<PluginState>,
    Extension(fleet): Extension<Fleet>,
) -> Json<GpuBoard> {
    let devices = fleet.live_devices().await;
    let (memory, utilisation, temperature, power) = futures::join!(
        fleet.gpu_now(GpuMetric::MemoryUsed, &devices),
        fleet.gpu_now(GpuMetric::Utilisation, &devices),
        fleet.gpu_now(GpuMetric::Temperature, &devices),
        fleet.gpu_now(GpuMetric::Power, &devices),
    );
    let problem = [&memory, &utilisation, &temperature, &power]
        .into_iter()
        .find_map(|answer| answer.as_ref().err().map(ToString::to_string));
    let [memory, utilisation, temperature, power] =
        [memory, utilisation, temperature, power].map(values_or_no_data);
    let gpus = devices
        .iter()
        .enumerate()
        .map(|(position, device)| GpuCard {
            node: device.node.to_string(),
            index: device.index,
            mig_instance: device.mig_instance,
            memory_used_bytes: value_at(&memory, position),
            utilisation_percent: value_at(&utilisation, position),
            temperature_celsius: value_at(&temperature, position),
            power_watts: value_at(&power, position),
        })
        .collect();
    Json(GpuBoard {
        read_at: state.clock.now(),
        problem,
        gpus,
    })
}

pub(crate) async fn overview(
    State(state): State<PluginState>,
    Extension(fleet): Extension<Fleet>,
) -> Json<OverviewBoard> {
    let (snapshot, served) = futures::join!(fleet.cluster_now(), fleet.served_by_tier());
    let (snapshot, problem) = match snapshot {
        Ok(snapshot) => (snapshot, None),
        Err(error) => (
            ClusterSnapshot {
                serving_collected: true,
                ..ClusterSnapshot::default()
            },
            Some(error.to_string()),
        ),
    };
    Json(OverviewBoard {
        read_at: state.clock.now(),
        problem,
        overview: overview::build(snapshot, fleet.devices(), fleet.shares(), &served),
    })
}

pub(crate) async fn history(
    State(state): State<PluginState>,
    Extension(fleet): Extension<Fleet>,
    params: Result<Query<HistoryParams>, QueryRejection>,
) -> Result<Json<HistoryBoard>, Problem> {
    let Query(HistoryParams { range }) = params.map_err(|_| unknown_range())?;
    let end = state.clock.now();
    let query = range.query(end).ok_or_else(unknown_range)?;
    let (answer, (cluster, cluster_problem)) =
        futures::join!(fleet.history(&query), fleet.cluster_history(&query));
    let step = range.step();
    let series = |points: &[Point]| with_gaps(points, step);
    Ok(Json(HistoryBoard {
        range,
        step_seconds: step.as_secs(),
        start: query.start(),
        end,
        problem: answer.problem.or(cluster_problem),
        cluster: ClusterSeries {
            gpu_memory_used_bytes: series(&cluster.gpu_memory_used),
            gpu_memory_total_bytes: series(&cluster.gpu_memory_total),
            gpu_node_memory_used_bytes: series(&cluster.gpu_node_memory_used),
            cpu_busy_percent: series(&cluster.cpu_busy),
        },
        units: answer
            .found
            .iter()
            .map(|unit| UnitSeries {
                node: unit.device.node.to_string(),
                index: unit.device.index,
                mig_instance: unit.device.mig_instance,
                utilisation_percent: series(&unit.utilisation),
                memory_used_bytes: series(&unit.memory_used),
                temperature_celsius: series(&unit.temperature),
                power_watts: series(&unit.power),
            })
            .collect(),
    }))
}

fn unknown_range() -> Problem {
    Problem::new(
        StatusCode::BAD_REQUEST,
        "unknown_range",
        "The range must be one of 1h, 6h, 24h or 7d.",
    )
}

pub(crate) async fn workloads(Extension(fleet): Extension<Fleet>) -> Json<WorkloadBoard> {
    let placed = fleet.workloads().await;
    Json(WorkloadBoard {
        problem: placed.problem,
        workloads: placed.found.into_iter().map(workload_card).collect(),
    })
}

pub(crate) async fn serving(Extension(fleet): Extension<Fleet>) -> Json<ServingBoard> {
    let serving = fleet.serving().await;
    Json(ServingBoard {
        problem: serving.problem,
        models: serving.found.iter().map(serving_card).collect(),
    })
}

pub(crate) async fn alerts(
    State(state): State<PluginState>,
    Extension(fleet): Extension<Fleet>,
) -> Result<Json<AlertBoard>, Problem> {
    service::keep_evaluating(&state).await?;
    let firing = service::firing(&state).await?;
    let cluster = fleet.cluster_alerts().await;
    Ok(Json(AlertBoard {
        checked_at: firing.checked_at,
        alerts: firing.alerts.into_iter().map(alert_card).collect(),
        cluster: cluster
            .found
            .into_iter()
            .map(|alert| ClusterAlertCard {
                name: alert.name,
                severity: alert.severity,
                summary: alert.summary,
                since: alert.since,
            })
            .collect(),
        cluster_problem: cluster.problem,
    }))
}

pub(crate) async fn acknowledge(
    State(state): State<PluginState>,
    caller: Caller,
    id: Result<Path<AlertId>, PathRejection>,
) -> Result<Json<AlertCard>, Problem> {
    let Path(id) = id.map_err(|_| unknown_alert())?;
    let alert = service::acknowledge(&state, id, caller.user()).await?;
    Ok(Json(alert_card(alert)))
}

impl From<MonitoringError> for Problem {
    fn from(error: MonitoringError) -> Self {
        match error {
            MonitoringError::UnknownAlert(_) => unknown_alert(),
            MonitoringError::Resolved(_) => Problem::new(
                StatusCode::CONFLICT,
                "alert_resolved",
                "This alert has already cleared, so there is nothing to acknowledge. The list now shows only the alerts still firing.",
            ),
            MonitoringError::Store(_) | MonitoringError::Encode(_) => {
                tracing::error!(%error, "the monitoring alerts could not be read or saved");
                Problem::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "alerts_unavailable",
                    "The alert list could not be read or saved. Try again in a minute; if it keeps failing, tell the platform administrator.",
                )
            }
        }
    }
}

fn unknown_alert() -> Problem {
    Problem::new(
        StatusCode::NOT_FOUND,
        "alert_not_found",
        "There is no alert with that id. Reload the monitoring page to see the alerts still firing.",
    )
}

fn values_or_no_data(answer: Result<Vec<GpuReading>, MetricsError>) -> Vec<Option<f64>> {
    answer
        .map(|readings| {
            readings
                .into_iter()
                .map(|reading| value(reading.reading))
                .collect()
        })
        .unwrap_or_default()
}

fn value_at(values: &[Option<f64>], position: usize) -> Option<f64> {
    values.get(position).copied().flatten()
}

fn value(reading: Reading) -> Option<f64> {
    match reading {
        Reading::Value(value) => Some(value),
        Reading::NoData => None,
    }
}

fn workload_card(placed: PlacedWorkload) -> WorkloadCard {
    let PlacedWorkload {
        booking,
        user,
        workload,
    } = placed;
    let (phase, failure) = match workload.phase {
        WorkloadPhase::Pending => ("pending", None),
        WorkloadPhase::Running => ("running", None),
        WorkloadPhase::Succeeded => ("succeeded", None),
        WorkloadPhase::Failed(reason) => ("failed", Some(reason)),
        WorkloadPhase::Terminating => ("terminating", None),
    };
    let gpu = workload.spec.gpu;
    WorkloadCard {
        node: workload.scheduled_on.map(|node| node.to_string()),
        namespace: workload.spec.namespace.to_string(),
        name: workload.spec.name.to_string(),
        booking,
        user,
        phase,
        failure,
        gpu_resource: gpu.as_ref().map(|gpu| gpu.resource.to_string()),
        gpu_count: gpu.map(|gpu| gpu.count.get()),
    }
}

fn serving_card(readings: &ServingReadings) -> ServingCard {
    ServingCard {
        model: readings.served.model.to_string(),
        tier: match readings.served.tier {
            Tier::Student => "student",
            Tier::Researcher => "researcher",
        },
        first_token_p50_seconds: value(readings.first_token_p50),
        first_token_p95_seconds: value(readings.first_token_p95),
        request_p95_seconds: value(readings.request_p95),
        requests_running: value(readings.running),
        requests_waiting: value(readings.waiting),
        tokens_per_second: value(readings.tokens_per_second),
    }
}

fn alert_card(alert: AlertRow) -> AlertCard {
    AlertCard {
        id: alert.id,
        rule: alert.rule,
        subject: alert.subject,
        threshold: alert.threshold,
        latest_value: alert.latest_value,
        peak_value: alert.peak_value,
        fired_at: alert.fired_at,
        last_seen_at: alert.last_seen_at,
        acknowledged_at: alert.acknowledged_at,
    }
}
