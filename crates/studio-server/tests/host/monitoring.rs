use std::collections::BTreeMap;
use std::error::Error;
use std::num::NonZeroU32;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona::{Admin, Faculty};
use studio_compute::fakes::InMemoryCompute;
use studio_compute::labels::Labels;
use studio_compute::names::{
    ImageRef, LabelKey, LabelValue, Namespace, ResourceName, WorkloadName,
};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::{GpuRequest, WorkloadKind, WorkloadSpec};
use studio_db::store;
use studio_monitoring::{ClusterAlert, ClusterAlerts, Monitoring};
use studio_plugin::{Clock, Plugin};
use studio_ports::fakes::{RecordedMetrics, ScriptedInference};
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::inference::{ModelId, Tier};
use studio_ports::metrics::{
    ClusterMetric, ClusterSnapshot, GpuMetric, GpuUnit, MetricsError, NodeUsage, PodMemory,
    PodName, Point, Reading, ServingMetric,
};
use studio_server::runner::{JobOutcome, JobRunner};
use time::Duration;

use crate::support::{Host, TestResult, host};

const TEACHING_MODEL: &str = "reva-student-chat";
const NAMESPACE: &str = "reva-inference";

struct Monitored {
    host: Host,
    metrics: Arc<RecordedMetrics>,
    compute: Arc<InMemoryCompute>,
    gpus: Vec<GpuDevice>,
    admin: String,
}

async fn monitored(compute_configured: bool) -> Result<Monitored, Box<dyn Error>> {
    let inference =
        ScriptedInference::new().with_chat_model(Tier::Student, ModelId::new(TEACHING_MODEL)?);
    monitored_serving(inference, compute_configured).await
}

async fn monitored_serving(
    inference: ScriptedInference,
    compute_configured: bool,
) -> Result<Monitored, Box<dyn Error>> {
    let metrics = Arc::new(RecordedMetrics::new());
    let inference = Arc::new(inference);
    let compute = Arc::new(InMemoryCompute::new([Namespace::new(NAMESPACE)?]));
    let worker_1 = NodeName::new("worker-1")?;
    let worker_2 = NodeName::new("worker-2")?;
    let gpus = vec![
        GpuDevice::whole(worker_2.clone(), 0),
        GpuDevice::whole(worker_2, 1),
        GpuDevice::mig(worker_1.clone(), 0, 1),
        GpuDevice::mig(worker_1.clone(), 0, 2),
        GpuDevice::mig(worker_1.clone(), 1, 1),
        GpuDevice::mig(worker_1, 1, 2),
    ];
    let monitoring = Monitoring::new(metrics.clone(), inference, gpus.clone());
    let monitoring = if compute_configured {
        monitoring.placing_workloads(compute.clone(), vec![Namespace::new(NAMESPACE)?])
    } else {
        monitoring
    };
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(monitoring)];
    let host = host(plugins).await?;
    let admin = host.sign_in(Admin).await?;
    Ok(Monitored {
        host,
        metrics,
        compute,
        gpus,
        admin,
    })
}

impl Monitored {
    async fn get(&self, path: &str) -> Result<Value, Box<dyn Error>> {
        let answer = self
            .host
            .send_as(&self.admin, Method::GET, path, None)
            .await?;
        assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.text);
        answer.json()
    }

    fn record(&self, unit: usize, metric: GpuMetric, value: f64) -> TestResult {
        let device = self.gpus.get(unit).ok_or("no such unit")?;
        self.metrics.record_gpu(
            device,
            metric,
            [Point {
                at: self.host.clock.now(),
                value,
            }],
        );
        Ok(())
    }

    async fn evaluate(&self) -> Result<Option<JobOutcome>, Box<dyn Error>> {
        let runner = JobRunner::new(
            self.host.state.clone(),
            Arc::clone(&self.host.metrics),
            self.host.registry.jobs(),
        );
        Ok(runner.tick().await?)
    }

    async fn firing_after_evaluation(&self) -> Result<Value, Box<dyn Error>> {
        self.get("/api/monitoring/alerts").await?;
        assert!(matches!(
            self.evaluate().await?,
            Some(JobOutcome::Succeeded(_))
        ));
        self.get("/api/monitoring/alerts").await
    }
}

fn labelled_workload(name: &str, labels: Labels) -> Result<WorkloadSpec, Box<dyn Error>> {
    Ok(WorkloadSpec {
        namespace: Namespace::new(NAMESPACE)?,
        name: WorkloadName::new(name)?,
        kind: WorkloadKind::Session,
        image: ImageRef::new("registry.example.org/lab:1")?,
        command: Vec::new(),
        labels,
        gpu: Some(GpuRequest {
            resource: ResourceName::new("nvidia.com/mig-2g.48gb")?,
            count: NonZeroU32::MIN,
        }),
        pinned_node: Some(NodeName::new("worker-1")?),
        memory_mib: NonZeroU32::MIN,
        env: BTreeMap::new(),
        volumes: Vec::new(),
        deadline: None,
    })
}

fn label(key: &str, value: &str) -> Result<(LabelKey, LabelValue), Box<dyn Error>> {
    Ok((LabelKey::new(key)?, LabelValue::new(value)?))
}

#[tokio::test]
async fn unplugging_the_metrics_fake_shows_no_data_on_every_panel_instead_of_zeros() -> TestResult {
    let monitored = monitored(true).await?;
    monitored.record(0, GpuMetric::Temperature, 64.0)?;
    monitored
        .metrics
        .faults()
        .fail_every_call(MetricsError::Unavailable("connection refused".to_owned()));

    let gpus = monitored.get("/api/monitoring/gpus").await?;
    let serving = monitored.get("/api/monitoring/serving").await?;

    let cards = gpus["gpus"].as_array().ok_or("no gpus")?;
    assert_eq!(cards.len(), 6);
    for card in cards {
        for reading in [
            "memory_used_bytes",
            "utilisation_percent",
            "temperature_celsius",
            "power_watts",
        ] {
            assert_eq!(card[reading], Value::Null, "{reading} on {card}");
        }
    }
    assert!(
        gpus["problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("connection refused"))
    );
    assert_eq!(
        serving["models"],
        json!([{
            "model": TEACHING_MODEL, "tier": "student",
            "first_token_p50_seconds": null, "first_token_p95_seconds": null,
            "request_p95_seconds": null, "requests_running": null, "requests_waiting": null,
            "tokens_per_second": null,
        }])
    );
    assert!(serving["problem"].is_string());
    Ok(())
}

#[tokio::test]
async fn a_unit_with_no_series_reads_no_data_while_the_others_read_values() -> TestResult {
    let monitored = monitored(true).await?;
    monitored.record(0, GpuMetric::Utilisation, 0.0)?;

    let gpus = monitored.get("/api/monitoring/gpus").await?;

    assert_eq!(gpus["problem"], Value::Null);
    assert_eq!(gpus["gpus"][0]["utilisation_percent"], 0.0);
    assert_eq!(gpus["gpus"][1]["utilisation_percent"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn serving_shows_the_teaching_model_latency_and_queue_depth() -> TestResult {
    let monitored = monitored(true).await?;
    let model = ModelId::new(TEACHING_MODEL)?;
    monitored
        .metrics
        .record_serving(&model, ServingMetric::TimeToFirstTokenP95, 4.2);
    monitored
        .metrics
        .record_serving(&model, ServingMetric::RequestsWaiting, 7.0);
    monitored
        .metrics
        .record_serving(&model, ServingMetric::TimeToFirstTokenP50, 0.6);
    monitored
        .metrics
        .record_serving(&model, ServingMetric::RequestLatencyP95, 21.5);
    monitored
        .metrics
        .record_serving(&model, ServingMetric::GenerationTokensPerSecond, 412.0);

    let serving = monitored.get("/api/monitoring/serving").await?;

    assert_eq!(
        serving,
        json!({
            "problem": null,
            "models": [{
                "model": TEACHING_MODEL, "tier": "student",
                "first_token_p50_seconds": 0.6, "first_token_p95_seconds": 4.2,
                "request_p95_seconds": 21.5, "requests_running": null, "requests_waiting": 7.0,
                "tokens_per_second": 412.0,
            }],
        })
    );
    Ok(())
}

#[tokio::test]
async fn workloads_name_the_booking_and_person_holding_each_gpu() -> TestResult {
    let monitored = monitored(true).await?;
    let [booking, user] = [
        label("studio.reva.edu.in/booking", "b-0193")?,
        label("studio.reva.edu.in/user", "u-0042")?,
    ];
    let booked = Labels::new()
        .with(booking.0, booking.1)
        .with(user.0, user.1);
    monitored
        .compute
        .create_workload(&labelled_workload("booking-b-0193", booked)?)
        .await?;
    monitored
        .compute
        .create_workload(&labelled_workload("someone-elses-pod", Labels::new())?)
        .await?;

    let board = monitored.get("/api/monitoring/workloads").await?;

    assert_eq!(
        board,
        json!({
            "problem": null,
            "workloads": [{
                "node": "worker-1", "namespace": NAMESPACE, "name": "booking-b-0193",
                "booking": "b-0193", "user": "u-0042", "phase": "pending", "failure": null,
                "gpu_resource": "nvidia.com/mig-2g.48gb", "gpu_count": 1,
            }],
        })
    );
    Ok(())
}

#[tokio::test]
async fn workloads_explain_when_no_cluster_connection_is_configured() -> TestResult {
    let monitored = monitored(false).await?;

    let board = monitored.get("/api/monitoring/workloads").await?;

    assert_eq!(board["workloads"], json!([]));
    assert!(
        board["problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("cluster connection"))
    );
    Ok(())
}

#[tokio::test]
async fn a_hot_gpu_fires_one_alert_and_it_resolves_when_the_gpu_cools() -> TestResult {
    let monitored = monitored(true).await?;
    monitored.record(2, GpuMetric::Temperature, 84.0)?;
    monitored.record(3, GpuMetric::Temperature, 86.5)?;

    let board = monitored.firing_after_evaluation().await?;

    assert_eq!(board["checked_at"], "2026-12-01T09:00:00Z");
    let alerts = board["alerts"].as_array().ok_or("no alerts")?;
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0]["rule"], "gpu_temperature");
    assert_eq!(alerts[0]["subject"], "worker-1 GPU 0");
    assert_eq!(alerts[0]["latest_value"], 86.5);
    assert_eq!(alerts[0]["threshold"], 82.0);
    assert_eq!(alerts[0]["acknowledged_at"], Value::Null);

    monitored.host.clock.advance(Duration::MINUTE);
    monitored.record(2, GpuMetric::Temperature, 70.0)?;
    monitored.record(3, GpuMetric::Temperature, 71.0)?;
    let board = monitored.firing_after_evaluation().await?;

    assert_eq!(board["alerts"], json!([]));
    assert_eq!(board["checked_at"], "2026-12-01T09:01:00Z");
    Ok(())
}

#[tokio::test]
async fn the_evaluation_job_runs_again_one_minute_later() -> TestResult {
    let monitored = monitored(true).await?;
    monitored.get("/api/monitoring/alerts").await?;

    let first = monitored.evaluate().await?;
    let too_early = monitored.evaluate().await?;
    monitored.host.clock.advance(Duration::MINUTE);
    let next = monitored.evaluate().await?;

    assert!(matches!(first, Some(JobOutcome::Succeeded(_))));
    assert_eq!(too_early, None);
    assert!(matches!(next, Some(JobOutcome::Succeeded(_))));
    Ok(())
}

#[tokio::test]
async fn missing_metrics_keep_a_firing_alert_open() -> TestResult {
    let monitored = monitored(true).await?;
    monitored.record(0, GpuMetric::Temperature, 90.0)?;
    monitored.firing_after_evaluation().await?;
    monitored
        .metrics
        .faults()
        .fail_every_call(MetricsError::Unavailable("connection refused".to_owned()));

    monitored.host.clock.advance(Duration::MINUTE);
    let board = monitored.firing_after_evaluation().await?;

    assert_eq!(board["alerts"][0]["subject"], "worker-2 GPU 0");
    assert_eq!(board["checked_at"], "2026-12-01T09:00:00Z");
    Ok(())
}

#[tokio::test]
async fn acknowledging_an_alert_is_recorded_in_the_audit_log() -> TestResult {
    let monitored = monitored(true).await?;
    monitored.metrics.record_serving(
        &ModelId::new(TEACHING_MODEL)?,
        ServingMetric::TimeToFirstTokenP95,
        41.0,
    );
    let board = monitored.firing_after_evaluation().await?;
    let id = board["alerts"][0]["id"].as_str().ok_or("no alert fired")?;
    let path = format!("/api/monitoring/alerts/{id}/acknowledge");

    let answer = monitored
        .host
        .send_as(&monitored.admin, Method::POST, &path, None)
        .await?;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    assert_eq!(answer.json()?["acknowledged_at"], "2026-12-01T09:00:00Z");
    let audit = store::audit_by_request(monitored.host.pool(), answer.request_id()?).await?;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].path, path);
    assert_eq!(audit[0].plugin.as_deref(), Some("monitoring"));
    assert_eq!(audit[0].status, Some(200));
    assert!(audit[0].actor.is_some());
    let board = monitored.get("/api/monitoring/alerts").await?;
    assert_eq!(
        board["alerts"][0]["acknowledged_at"],
        "2026-12-01T09:00:00Z"
    );
    Ok(())
}

#[tokio::test]
async fn a_slow_model_served_on_both_routers_fires_one_alert() -> TestResult {
    let model = ModelId::new(TEACHING_MODEL)?;
    let inference = ScriptedInference::new()
        .with_chat_model(Tier::Student, model.clone())
        .with_chat_model(Tier::Researcher, model.clone());
    let monitored = monitored_serving(inference, true).await?;
    monitored
        .metrics
        .record_serving(&model, ServingMetric::TimeToFirstTokenP95, 33.0);

    let board = monitored.firing_after_evaluation().await?;

    assert_eq!(board["alerts"].as_array().map(Vec::len), Some(1));
    assert_eq!(board["alerts"][0]["subject"], TEACHING_MODEL);
    Ok(())
}

#[tokio::test]
async fn a_cleared_alert_cannot_be_acknowledged() -> TestResult {
    let monitored = monitored(true).await?;
    monitored.record(1, GpuMetric::Temperature, 83.0)?;
    let board = monitored.firing_after_evaluation().await?;
    let id = board["alerts"][0]["id"]
        .as_str()
        .ok_or("no alert fired")?
        .to_owned();
    monitored.host.clock.advance(Duration::MINUTE);
    monitored.record(1, GpuMetric::Temperature, 60.0)?;
    monitored.firing_after_evaluation().await?;

    let answer = monitored
        .host
        .send_as(
            &monitored.admin,
            Method::POST,
            &format!("/api/monitoring/alerts/{id}/acknowledge"),
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(answer.json()?["code"], "alert_resolved");
    Ok(())
}

#[tokio::test]
async fn an_unknown_alert_is_not_found() -> TestResult {
    let monitored = monitored(true).await?;

    for path in [
        "/api/monitoring/alerts/0193a3c2-7f00-7000-8000-000000000000/acknowledge",
        "/api/monitoring/alerts/not-an-id/acknowledge",
    ] {
        let answer = monitored
            .host
            .send_as(&monitored.admin, Method::POST, path, None)
            .await?;

        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(answer.json()?["code"], "alert_not_found");
    }
    Ok(())
}

#[tokio::test]
async fn faculty_can_neither_read_nor_acknowledge_alerts() -> TestResult {
    let monitored = monitored(true).await?;
    let faculty = monitored.host.sign_in(Faculty).await?;

    let read = monitored
        .host
        .send_as(&faculty, Method::GET, "/api/monitoring/alerts", None)
        .await?;
    let acknowledge = monitored
        .host
        .send_as(
            &faculty,
            Method::POST,
            "/api/monitoring/alerts/0193a3c2-7f00-7000-8000-000000000000/acknowledge",
            None,
        )
        .await?;

    assert_eq!(read.status, StatusCode::FORBIDDEN);
    assert_eq!(acknowledge.status, StatusCode::FORBIDDEN);
    Ok(())
}

fn seconds_before_now(monitored: &Monitored, seconds: i64) -> time::OffsetDateTime {
    monitored.host.clock.now() - Duration::seconds(seconds)
}

#[tokio::test]
async fn history_picks_a_step_that_keeps_each_range_near_three_hundred_points() -> TestResult {
    let monitored = monitored(true).await?;

    for (range, step) in [("1h", 15), ("6h", 90), ("24h", 300), ("7d", 2400)] {
        let history = monitored
            .get(&format!("/api/monitoring/history?range={range}"))
            .await?;

        assert_eq!(history["range"], range);
        assert_eq!(history["step_seconds"], step, "{range}");
        assert_eq!(history["units"].as_array().map(Vec::len), Some(6));
    }
    Ok(())
}

#[tokio::test]
async fn history_marks_missing_stretches_as_gaps_and_never_as_zeros() -> TestResult {
    let monitored = monitored(true).await?;
    let first = monitored.gpus.first().ok_or("no unit")?;
    let offsets = [90, 75, 60, 15, 0];
    monitored.metrics.record_gpu(
        first,
        GpuMetric::Utilisation,
        offsets.map(|offset| Point {
            at: seconds_before_now(&monitored, offset),
            value: f64::from(100 - i32::try_from(offset).unwrap_or(0)),
        }),
    );
    let now = monitored.host.clock.now().unix_timestamp();

    let history = monitored.get("/api/monitoring/history?range=1h").await?;

    assert_eq!(history["problem"], Value::Null);
    assert_eq!(
        history["units"][0]["utilisation_percent"],
        json!([
            [now - 90, 10.0],
            [now - 75, 25.0],
            [now - 60, 40.0],
            [now - 45, null],
            [now - 15, 85.0],
            [now, 100.0],
        ])
    );
    assert_eq!(history["units"][0]["power_watts"], json!([]));
    assert_eq!(history["units"][1]["utilisation_percent"], json!([]));
    Ok(())
}

#[tokio::test]
async fn history_explains_when_the_metrics_service_is_down() -> TestResult {
    let monitored = monitored(true).await?;
    monitored
        .metrics
        .faults()
        .fail_every_call(MetricsError::Unavailable("connection refused".to_owned()));

    let history = monitored.get("/api/monitoring/history?range=6h").await?;

    assert!(
        history["problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("connection refused"))
    );
    assert_eq!(history["units"][0]["temperature_celsius"], json!([]));
    Ok(())
}

#[tokio::test]
async fn history_refuses_a_range_outside_the_allow_list() -> TestResult {
    let monitored = monitored(true).await?;

    for path in [
        "/api/monitoring/history?range=30d",
        "/api/monitoring/history?range=",
        "/api/monitoring/history",
    ] {
        let answer = monitored
            .host
            .send_as(&monitored.admin, Method::GET, path, None)
            .await?;

        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(answer.json()?["code"], "unknown_range");
    }
    Ok(())
}

#[tokio::test]
async fn faculty_cannot_read_history() -> TestResult {
    let monitored = monitored(true).await?;
    let faculty = monitored.host.sign_in(Faculty).await?;

    let answer = monitored
        .host
        .send_as(
            &faculty,
            Method::GET,
            "/api/monitoring/history?range=1h",
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    Ok(())
}

const GIB: f64 = 1_073_741_824.0;

fn chat_engine() -> PodName {
    PodName {
        namespace: NAMESPACE.to_owned(),
        pod: "student-llm-5d9f7-x2k9q".to_owned(),
        container: Some("vllm".to_owned()),
    }
}

fn gpu_unit(device: GpuDevice, used_gib: f64, free_gib: f64, holders: Vec<PodName>) -> GpuUnit {
    GpuUnit {
        device,
        product: Some("NVIDIA RTX PRO 6000".to_owned()),
        profile: None,
        memory_used_bytes: Reading::Value(used_gib * GIB),
        memory_free_bytes: Reading::Value(free_gib * GIB),
        memory_reserved_bytes: Reading::Value(0.5 * GIB),
        activity_percent: Reading::Value(4.0),
        temperature_celsius: Reading::Value(51.0),
        power_watts: Reading::Value(140.0),
        holders,
    }
}

fn gpu_node(name: &str, used_gib: f64) -> Result<NodeUsage, Box<dyn Error>> {
    Ok(NodeUsage {
        node: NodeName::new(name)?,
        memory_total_bytes: Reading::Value(512.0 * GIB),
        memory_available_bytes: Reading::Value((512.0 - used_gib) * GIB),
        cpu_busy_percent: Reading::Value(25.0),
        cpu_count: Reading::Value(128.0),
        top_pods: vec![PodMemory {
            pod: chat_engine(),
            memory_bytes: 18.0 * GIB,
        }],
    })
}

#[tokio::test]
async fn overview_totals_memory_and_names_who_holds_each_gpu() -> TestResult {
    let monitored = monitored(true).await?;
    let worker_1 = NodeName::new("worker-1")?;
    let worker_2 = NodeName::new("worker-2")?;
    monitored.metrics.record_cluster(ClusterSnapshot {
        gpus: vec![
            GpuUnit {
                profile: Some("2g.48gb".to_owned()),
                ..gpu_unit(
                    GpuDevice::mig(worker_1.clone(), 0, 1),
                    43.0,
                    4.5,
                    vec![chat_engine()],
                )
            },
            gpu_unit(GpuDevice::whole(worker_2.clone(), 1), 0.0, 95.5, Vec::new()),
        ],
        nodes: vec![gpu_node("worker-1", 112.0)?, gpu_node("worker-2", 212.0)?],
        serving_collected: false,
    });

    let overview = monitored.get("/api/monitoring/overview").await?;

    assert_eq!(overview["problem"], Value::Null);
    assert_eq!(overview["summary"]["gpu_memory_used_bytes"], 44.0 * GIB);
    assert_eq!(overview["summary"]["gpu_memory_total_bytes"], 144.0 * GIB);
    assert_eq!(
        overview["summary"]["gpu_node_memory_used_bytes"],
        324.0 * GIB
    );
    assert_eq!(
        overview["summary"]["gpu_node_memory_total_bytes"],
        1024.0 * GIB
    );
    assert_eq!(overview["summary"]["devices_total"], 5);
    assert_eq!(overview["summary"]["devices_in_use"], 1);
    let held = overview["devices"]
        .as_array()
        .and_then(|devices| {
            devices
                .iter()
                .find(|card| card["mig_instance"] == 1 && card["index"] == 0)
        })
        .ok_or("no slice")?;
    assert_eq!(held["use"], "serving");
    assert_eq!(
        held["use_label"],
        format!("Student chat model ({TEACHING_MODEL})")
    );
    assert_eq!(
        held["pods"],
        json!([{ "namespace": NAMESPACE, "pod": "student-llm-5d9f7-x2k9q" }])
    );
    assert_eq!(held["profile"], "2g.48gb");
    let idle = overview["devices"]
        .as_array()
        .and_then(|devices| {
            devices
                .iter()
                .find(|card| card["node"] == "worker-2" && card["index"] == 1)
        })
        .ok_or("no whole gpu")?;
    assert_eq!(idle["use_label"], "Free");
    assert_eq!(
        overview["nodes"][0]["top_pods"][0]["pod"],
        "student-llm-5d9f7-x2k9q"
    );
    assert!(
        overview["notes"][0]
            .as_str()
            .is_some_and(|note| note.contains("not scraped by Prometheus"))
    );
    Ok(())
}

#[tokio::test]
async fn overview_says_why_it_has_no_figures_when_prometheus_is_down() -> TestResult {
    let monitored = monitored(true).await?;
    monitored
        .metrics
        .faults()
        .fail_every_call(MetricsError::Unavailable("connection refused".to_owned()));

    let overview = monitored.get("/api/monitoring/overview").await?;

    assert!(
        overview["problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("connection refused"))
    );
    assert_eq!(overview["summary"]["gpu_memory_used_bytes"], Value::Null);
    assert_eq!(overview["summary"]["cpu_busy_percent"], Value::Null);
    assert_eq!(overview["devices"].as_array().map(Vec::len), Some(6));
    assert_eq!(overview["notes"], json!([]));
    Ok(())
}

#[tokio::test]
async fn history_carries_the_cluster_totals() -> TestResult {
    let monitored = monitored(true).await?;
    let now = monitored.host.clock.now();
    monitored.metrics.record_cluster_total(
        ClusterMetric::GpuMemoryUsed,
        [
            Point {
                at: now - Duration::seconds(15),
                value: 130.0 * GIB,
            },
            Point {
                at: now,
                value: 131.0 * GIB,
            },
        ],
    );

    let history = monitored.get("/api/monitoring/history?range=1h").await?;

    let used = history["cluster"]["gpu_memory_used_bytes"]
        .as_array()
        .ok_or("no series")?;
    assert_eq!(used.len(), 2);
    assert_eq!(used[1][1], 131.0 * GIB);
    assert_eq!(history["cluster"]["cpu_busy_percent"], json!([]));
    Ok(())
}

struct Firing(Result<Vec<ClusterAlert>, String>);

#[async_trait::async_trait]
impl ClusterAlerts for Firing {
    async fn firing(&self) -> Result<Vec<ClusterAlert>, String> {
        self.0.clone()
    }
}

fn cluster_alert(name: &str, summary: &str) -> ClusterAlert {
    ClusterAlert {
        name: name.to_owned(),
        severity: Some("warning".to_owned()),
        summary: Some(summary.to_owned()),
        since: Some("2026-12-01T08:00:00Z".to_owned()),
    }
}

async fn hearing(alerts: Firing) -> Result<(Host, String), Box<dyn Error>> {
    let metrics = Arc::new(RecordedMetrics::new());
    let inference = Arc::new(ScriptedInference::new());
    let monitoring =
        Monitoring::new(metrics, inference, Vec::new()).hearing_cluster_alerts(Arc::new(alerts));
    let host = host(vec![Box::new(monitoring)]).await?;
    let admin = host.sign_in(Admin).await?;
    Ok((host, admin))
}

#[tokio::test]
async fn the_cluster_alerts_are_listed_beside_the_studio_alerts_without_the_watchdog() -> TestResult
{
    let (host, admin) = hearing(Firing(Ok(vec![
        cluster_alert("Watchdog", "The alerting pipeline is working."),
        cluster_alert("KubePodCrashLooping", "A pod keeps restarting."),
    ])))
    .await?;

    let answer = host
        .send_as(&admin, Method::GET, "/api/monitoring/alerts", None)
        .await?;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    let board = answer.json()?;
    assert_eq!(
        board["cluster"],
        json!([{
            "name": "KubePodCrashLooping",
            "severity": "warning",
            "summary": "A pod keeps restarting.",
            "since": "2026-12-01T08:00:00Z",
        }])
    );
    assert_eq!(board["cluster_problem"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn an_unreachable_alert_sender_is_named_and_the_studio_alerts_still_load() -> TestResult {
    let (host, admin) = hearing(Firing(Err("connection refused".to_owned()))).await?;

    let answer = host
        .send_as(&admin, Method::GET, "/api/monitoring/alerts", None)
        .await?;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    let board = answer.json()?;
    assert_eq!(board["cluster"], json!([]));
    assert_eq!(board["alerts"], json!([]));
    assert!(
        board["cluster_problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("could not be read"))
    );
    Ok(())
}
