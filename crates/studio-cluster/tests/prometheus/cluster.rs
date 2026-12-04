use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::metrics::{ClusterSnapshot, MetricsSource, PodMemory, PodName, Reading};

use crate::fake::{FakePrometheus, Fixture, MEBIBYTE, TestResult};

const GIBIBYTE: f64 = 1_073_741_824.0;

async fn live_cluster(serving: bool) -> TestResult<ClusterSnapshot> {
    let mut fixtures = vec![
        Fixture::instant(
            "DCGM_FI_DEV_FB_USED",
            include_str!("fixtures/dcgm_fb_used_now.json"),
        ),
        Fixture::instant(
            "DCGM_FI_DEV_FB_FREE",
            include_str!("fixtures/dcgm_fb_free_now.json"),
        ),
        Fixture::instant(
            "DCGM_FI_DEV_FB_RESERVED",
            include_str!("fixtures/dcgm_fb_reserved_now.json"),
        ),
        Fixture::instant(
            "DCGM_FI_PROF_GR_ENGINE_ACTIVE",
            include_str!("fixtures/dcgm_engine_active_now.json"),
        ),
        Fixture::instant(
            "DCGM_FI_DEV_GPU_TEMP",
            include_str!("fixtures/dcgm_temperature_parents_now.json"),
        ),
        Fixture::instant(
            "DCGM_FI_DEV_POWER_USAGE",
            include_str!("fixtures/dcgm_power_parents_now.json"),
        ),
        Fixture::instant(
            "node_memory_MemTotal_bytes",
            include_str!("fixtures/node_memory_total_now.json"),
        ),
        Fixture::instant(
            "node_memory_MemAvailable_bytes",
            include_str!("fixtures/node_memory_available_now.json"),
        ),
        Fixture::instant(
            "avg by (nodename)",
            include_str!("fixtures/node_cpu_busy_now.json"),
        ),
        Fixture::instant(
            "count by (nodename)",
            include_str!("fixtures/node_cpu_count_now.json"),
        ),
        Fixture::instant(
            "container_memory_working_set_bytes",
            include_str!("fixtures/top_pods_now.json"),
        ),
    ];
    if serving {
        fixtures.push(Fixture::instant(
            "vllm:",
            include_str!("fixtures/serving_series_counted.json"),
        ));
    }
    let prometheus = FakePrometheus::start(fixtures).await?;
    Ok(prometheus.source()?.cluster_now().await?)
}

fn pod(namespace: &str, pod: &str, container: Option<&str>) -> PodName {
    PodName {
        namespace: namespace.to_owned(),
        pod: pod.to_owned(),
        container: container.map(str::to_owned),
    }
}

#[tokio::test]
async fn lists_four_mig_slices_and_two_whole_gpus_without_their_parent_rows() -> TestResult {
    let snapshot = live_cluster(false).await?;

    let worker_1 = NodeName::new("worker-1")?;
    let worker_2 = NodeName::new("worker-2")?;
    let devices: Vec<GpuDevice> = snapshot
        .gpus
        .iter()
        .map(|unit| unit.device.clone())
        .collect();
    assert_eq!(
        devices,
        [
            GpuDevice::mig(worker_1.clone(), 0, 1),
            GpuDevice::mig(worker_1.clone(), 0, 2),
            GpuDevice::mig(worker_1.clone(), 1, 1),
            GpuDevice::mig(worker_1, 1, 2),
            GpuDevice::whole(worker_2.clone(), 0),
            GpuDevice::whole(worker_2, 1),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn reads_used_free_and_reserved_memory_in_bytes() -> TestResult {
    let snapshot = live_cluster(false).await?;

    let busy = &snapshot.gpus[4];
    assert_eq!(busy.memory_used_bytes, Reading::Value(87_000.0 * MEBIBYTE));
    assert_eq!(busy.memory_free_bytes, Reading::Value(9_200.0 * MEBIBYTE));
    assert_eq!(busy.memory_reserved_bytes, Reading::Value(600.0 * MEBIBYTE));
    let slice = &snapshot.gpus[0];
    assert_eq!(slice.profile.as_deref(), Some("2g.48gb"));
    assert_eq!(
        slice.product.as_deref(),
        Some("NVIDIA RTX PRO 6000 Blackwell Server Edition")
    );
    Ok(())
}

#[tokio::test]
async fn names_every_pod_that_holds_a_unit_and_none_for_a_free_one() -> TestResult {
    let snapshot = live_cluster(false).await?;

    assert_eq!(
        snapshot.gpus[0].holders,
        [pod(
            "reva-inference",
            "student-llm-5d9f7-x2k9q",
            Some("vllm")
        )]
    );
    assert_eq!(
        snapshot.gpus[4].holders,
        [
            pod(
                "reva-inference",
                "researcher-embed-7b9d-k2j4h",
                Some("embed")
            ),
            pod("reva-inference", "researcher-llm-6c4f2-p8w1m", Some("vllm")),
        ]
    );
    assert_eq!(snapshot.gpus[1].holders, Vec::<PodName>::new());
    assert_eq!(snapshot.gpus[5].holders, Vec::<PodName>::new());
    Ok(())
}

#[tokio::test]
async fn activity_comes_from_the_engine_counter_on_slices_and_whole_gpus() -> TestResult {
    let snapshot = live_cluster(false).await?;

    let activity: Vec<Reading> = snapshot
        .gpus
        .iter()
        .map(|unit| unit.activity_percent)
        .collect();
    assert_eq!(
        activity,
        [
            Reading::Value(25.0),
            Reading::Value(0.0),
            Reading::Value(62.0),
            Reading::NoData,
            Reading::Value(41.0),
            Reading::Value(0.0),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn slices_borrow_the_temperature_and_power_of_their_gpu() -> TestResult {
    let snapshot = live_cluster(false).await?;

    let readings: Vec<(Reading, Reading)> = snapshot
        .gpus
        .iter()
        .map(|unit| (unit.temperature_celsius, unit.power_watts))
        .collect();
    assert_eq!(
        readings[..3],
        [
            (Reading::Value(48.0), Reading::Value(121.5)),
            (Reading::Value(48.0), Reading::Value(121.5)),
            (Reading::Value(55.0), Reading::Value(233.0)),
        ]
    );
    assert_eq!(readings[4], (Reading::Value(61.0), Reading::Value(280.5)));
    Ok(())
}

#[tokio::test]
async fn reads_memory_cpu_and_the_largest_pods_per_node() -> TestResult {
    let snapshot = live_cluster(false).await?;

    let names: Vec<String> = snapshot
        .nodes
        .iter()
        .map(|node| node.node.to_string())
        .collect();
    assert_eq!(names, ["cp-1", "worker-1", "worker-2"]);
    let worker_2 = &snapshot.nodes[2];
    assert_eq!(
        worker_2.memory_total_bytes,
        Reading::Value(512.0 * GIBIBYTE)
    );
    assert_eq!(
        worker_2.memory_available_bytes,
        Reading::Value(300.0 * GIBIBYTE)
    );
    assert_eq!(worker_2.cpu_busy_percent, Reading::Value(55.0));
    assert_eq!(worker_2.cpu_count, Reading::Value(128.0));
    let largest: Vec<(&str, f64)> = worker_2
        .top_pods
        .iter()
        .map(|pod| (pod.pod.pod.as_str(), pod.memory_bytes))
        .collect();
    assert_eq!(
        largest,
        [
            ("researcher-llm-6c4f2-p8w1m", 40.0 * GIBIBYTE),
            ("prometheus-0", 9.0 * GIBIBYTE),
            ("researcher-embed-7b9d-k2j4h", 6.0 * GIBIBYTE),
        ]
    );
    assert_eq!(snapshot.nodes[0].top_pods, Vec::<PodMemory>::new());
    Ok(())
}

#[tokio::test]
async fn says_whether_any_serving_metrics_are_collected() -> TestResult {
    assert!(!live_cluster(false).await?.serving_collected);
    assert!(live_cluster(true).await?.serving_collected);
    Ok(())
}

#[tokio::test]
async fn an_empty_prometheus_gives_an_empty_cluster_not_zeros() -> TestResult {
    let prometheus = FakePrometheus::start(Vec::new()).await?;

    let snapshot = prometheus.source()?.cluster_now().await?;

    assert_eq!(snapshot, ClusterSnapshot::default());
    Ok(())
}
