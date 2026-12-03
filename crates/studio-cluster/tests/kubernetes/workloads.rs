use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value, json};
use studio_compute::names::{ClaimName, LabelKey, LabelValue, Namespace, WorkloadName};
use studio_compute::provider::{ComputeError, ComputeProvider};
use studio_compute::workload::{ClaimMount, WorkloadKind, WorkloadPhase};
use studio_ports::gpu::NodeName;

use crate::support::fake_api::{FakeKubernetes, Kind};
use crate::support::{
    BOOKING, MIG, NAMESPACE, TestResult, USER, booked, by_booking, fixture, provider,
};

fn assert_locked_down(pod_spec: &Value) {
    assert_eq!(pod_spec["automountServiceAccountToken"], false);
    assert_eq!(
        pod_spec["securityContext"],
        json!({
            "runAsNonRoot": true,
            "seccompProfile": { "type": "RuntimeDefault" },
            "fsGroup": 10001,
            "fsGroupChangePolicy": "OnRootMismatch"
        })
    );
    for host_access in ["hostNetwork", "hostPID", "hostIPC"] {
        assert_eq!(pod_spec[host_access], Value::Null, "{host_access} is set");
    }
    for volume in pod_spec["volumes"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
    {
        let kinds: Vec<&String> = volume
            .as_object()
            .map(|fields| fields.keys().filter(|key| *key != "name").collect())
            .unwrap_or_default();
        assert_eq!(kinds, ["persistentVolumeClaim"], "{volume} is not a claim");
    }
    let containers = pod_spec["containers"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    assert_eq!(containers.len(), 1);
    for container in containers {
        assert_eq!(
            container["securityContext"],
            json!({
                "privileged": false,
                "allowPrivilegeEscalation": false,
                "capabilities": { "drop": ["ALL"] }
            })
        );
    }
}

#[tokio::test]
async fn every_session_and_job_runs_unprivileged_without_host_access() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let provider = provider(&fake)?;
    let session = booked("session-b-2340", WorkloadKind::Session, "b-2340")?;
    let job = booked("finetune-b-2341", WorkloadKind::BatchJob, "b-2341")?;
    let mut bare = booked("session-b-2342", WorkloadKind::Session, "b-2342")?;
    bare.gpu = None;
    bare.pinned_node = None;
    for spec in [&session, &job, &bare] {
        provider.create_workload(spec).await?;
    }

    for name in ["session-b-2340", "session-b-2342"] {
        let pod = fake
            .object(Kind::Pod, NAMESPACE, name)
            .ok_or("the pod was not created")?;
        assert_locked_down(&pod["spec"]);
    }
    let job = fake
        .object(Kind::Job, NAMESPACE, "finetune-b-2341")
        .ok_or("the job was not created")?;
    assert_locked_down(&job["spec"]["template"]["spec"]);
    Ok(())
}

#[tokio::test]
async fn a_queued_job_keeps_the_locked_down_pod_and_mounts_only_its_checkpoint_claim() -> TestResult
{
    let fake = FakeKubernetes::start().await?;
    let mut spec = booked("experiment-0193-1", WorkloadKind::BatchJob, "b-2350")?;
    spec.pinned_node = None;
    spec.labels = spec.labels.with(
        LabelKey::new("kueue.x-k8s.io/queue-name")?,
        LabelValue::new("researcher-jobs")?,
    );
    spec.env = BTreeMap::from([(
        "CHECKPOINT_DIR".to_owned(),
        "/checkpoints/u-0418/resnet/".to_owned(),
    )]);
    spec.volumes = vec![ClaimMount {
        claim: ClaimName::new("researcher-checkpoints")?,
        mount_path: "/checkpoints/u-0418".to_owned(),
        sub_path: Some("u-0418".to_owned()),
        read_only: false,
    }];
    spec.deadline = Some(Duration::from_secs(8 * 3600));

    let created = provider(&fake)?.create_workload(&spec).await?;

    assert_eq!(created.spec, spec);
    let job = fake
        .object(Kind::Job, NAMESPACE, "experiment-0193-1")
        .ok_or("the job was not created")?;
    let pod = &job["spec"]["template"]["spec"];
    assert_locked_down(pod);
    assert_eq!(job["spec"]["activeDeadlineSeconds"], 28_800);
    assert_eq!(pod["activeDeadlineSeconds"], Value::Null);
    assert_eq!(
        pod["volumes"],
        json!([{ "name": "volume-0", "persistentVolumeClaim": { "claimName": "researcher-checkpoints" } }])
    );
    assert_eq!(
        pod["containers"][0]["volumeMounts"],
        json!([{ "name": "volume-0", "mountPath": "/checkpoints/u-0418", "subPath": "u-0418" }])
    );
    assert_eq!(
        pod["containers"][0]["env"],
        json!([{ "name": "CHECKPOINT_DIR", "value": "/checkpoints/u-0418/resnet/" }])
    );
    Ok(())
}

#[tokio::test]
async fn a_read_only_claim_is_mounted_read_only_and_reads_back_so() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let mut spec = booked("finetune-b-2360", WorkloadKind::BatchJob, "b-2360")?;
    spec.volumes = vec![
        ClaimMount {
            claim: ClaimName::new("finetune-artefacts")?,
            mount_path: "/artefacts/finetune".to_owned(),
            sub_path: None,
            read_only: false,
        },
        ClaimMount {
            claim: ClaimName::new("finetune-models")?,
            mount_path: "/data/models".to_owned(),
            sub_path: None,
            read_only: true,
        },
    ];

    let created = provider(&fake)?.create_workload(&spec).await?;

    assert_eq!(created.spec, spec);
    let job = fake
        .object(Kind::Job, NAMESPACE, "finetune-b-2360")
        .ok_or("the job was not created")?;
    let pod = &job["spec"]["template"]["spec"];
    assert_eq!(
        pod["volumes"],
        json!([
            { "name": "volume-0", "persistentVolumeClaim": { "claimName": "finetune-artefacts" } },
            { "name": "volume-1", "persistentVolumeClaim": { "claimName": "finetune-models", "readOnly": true } }
        ])
    );
    assert_eq!(
        pod["containers"][0]["volumeMounts"],
        json!([
            { "name": "volume-0", "mountPath": "/artefacts/finetune" },
            { "name": "volume-1", "mountPath": "/data/models", "readOnly": true }
        ])
    );
    Ok(())
}

#[tokio::test]
async fn session_becomes_a_labelled_pod_pinned_to_its_node() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let spec = booked("session-b-2301", WorkloadKind::Session, "b-2301")?;

    let created = provider(&fake)?.create_workload(&spec).await?;

    assert_eq!(created.spec, spec);
    assert_eq!(created.phase, WorkloadPhase::Pending);
    let pod = fake
        .object(Kind::Pod, NAMESPACE, "session-b-2301")
        .ok_or("the pod was not created")?;
    assert_eq!(pod["metadata"]["labels"][BOOKING], "b-2301");
    assert_eq!(pod["metadata"]["labels"][USER], "u-0418");
    assert_eq!(pod["spec"]["automountServiceAccountToken"], false);
    assert_eq!(
        pod["spec"]["affinity"]["nodeAffinity"]["requiredDuringSchedulingIgnoredDuringExecution"]["nodeSelectorTerms"]
            [0]["matchFields"][0],
        json!({ "key": "metadata.name", "operator": "In", "values": ["gpu-researcher-01"] })
    );
    assert_eq!(
        pod["spec"]["containers"][0]["resources"]["limits"],
        json!({ "memory": "16384Mi", MIG: "1" })
    );
    Ok(())
}

#[tokio::test]
async fn running_session_reads_back_its_spec_phase_and_node() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    fake.insert(Kind::Pod, fixture("session-running.json")?);
    let name = WorkloadName::new("session-b-2288")?;

    let read = provider(&fake)?
        .workload(&Namespace::new(NAMESPACE)?, &name)
        .await?
        .ok_or("the session was not found")?;

    let expected = booked("session-b-2288", WorkloadKind::Session, "b-2288")?;
    assert_eq!(read.spec.labels, expected.labels);
    assert_eq!(read.spec.gpu, expected.gpu);
    assert_eq!(read.spec.pinned_node, expected.pinned_node);
    assert_eq!(read.spec.memory_mib, expected.memory_mib);
    assert_eq!(read.spec.command, ["start-notebook.sh", "--no-browser"]);
    assert_eq!(read.phase, WorkloadPhase::Running);
    assert_eq!(read.scheduled_on, Some(NodeName::new("gpu-researcher-01")?));
    Ok(())
}

#[tokio::test]
async fn a_finished_container_hands_back_its_termination_message() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let mut pod = fixture("session-running.json")?;
    pod["status"]["phase"] = "Succeeded".into();
    pod["status"]["containerStatuses"] = serde_json::json!([
        { "name": "workload", "state": { "terminated": { "exitCode": 0, "message": "{\"loss\":[[1,2.5]]}" } } }
    ]);
    fake.insert(Kind::Pod, pod);

    let read = provider(&fake)?
        .workload(
            &Namespace::new(NAMESPACE)?,
            &WorkloadName::new("session-b-2288")?,
        )
        .await?
        .ok_or("the session was not found")?;

    assert_eq!(read.phase, WorkloadPhase::Succeeded);
    assert_eq!(read.report.as_deref(), Some("{\"loss\":[[1,2.5]]}"));
    Ok(())
}

#[tokio::test]
async fn failed_job_reports_why_it_failed() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    fake.insert(Kind::Job, fixture("job-failed.json")?);

    let read = provider(&fake)?
        .workload(
            &Namespace::new(NAMESPACE)?,
            &WorkloadName::new("finetune-b-2275")?,
        )
        .await?
        .ok_or("the job was not found")?;

    assert_eq!(read.spec.kind, WorkloadKind::BatchJob);
    assert_eq!(read.spec.memory_mib.get(), 98_304);
    assert_eq!(
        read.phase,
        WorkloadPhase::Failed("Job has reached the specified backoff limit".to_owned())
    );
    Ok(())
}

#[tokio::test]
async fn started_job_is_running_on_the_node_of_its_pod() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let provider = provider(&fake)?;
    let spec = booked("finetune-b-2310", WorkloadKind::BatchJob, "b-2310")?;
    provider.create_workload(&spec).await?;
    fake.start_job(NAMESPACE, "finetune-b-2310", "gpu-researcher-01");

    let read = provider
        .workload(&spec.namespace, &spec.name)
        .await?
        .ok_or("the job was not found")?;

    assert_eq!(read.phase, WorkloadPhase::Running);
    assert_eq!(read.scheduled_on, Some(NodeName::new("gpu-researcher-01")?));
    Ok(())
}

#[tokio::test]
async fn listing_by_booking_returns_the_job_but_not_its_pod() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let provider = provider(&fake)?;
    let job = booked("finetune-b-2311", WorkloadKind::BatchJob, "b-2311")?;
    let other = booked("session-b-2312", WorkloadKind::Session, "b-2312")?;
    provider.create_workload(&job).await?;
    provider.create_workload(&other).await?;

    let listed = provider
        .list_workloads(&job.namespace, &by_booking("b-2311")?)
        .await?;

    let names: Vec<&str> = listed
        .iter()
        .map(|workload| workload.spec.name.as_str())
        .collect();
    assert_eq!(names, ["finetune-b-2311"]);
    Ok(())
}

#[tokio::test]
async fn pods_the_studio_did_not_create_are_not_read_listed_or_deleted() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let provider = provider(&fake)?;
    let namespace = Namespace::new(NAMESPACE)?;
    let foreign = WorkloadName::new("vllm-researcher-0")?;
    fake.insert(Kind::Pod, fixture("pod-unmanaged.json")?);
    fake.insert(Kind::Pod, fixture("session-running.json")?);

    let read = provider.workload(&namespace, &foreign).await?;
    let listed = provider
        .list_workloads(&namespace, &by_booking("b-2288")?)
        .await?;
    provider
        .delete_workload(&namespace, &foreign, Duration::ZERO)
        .await?;

    assert_eq!(read, None);
    let names: Vec<&str> = listed
        .iter()
        .map(|workload| workload.spec.name.as_str())
        .collect();
    assert_eq!(names, ["session-b-2288"]);
    let kept = fake
        .object(Kind::Pod, NAMESPACE, "vllm-researcher-0")
        .ok_or("the foreign pod was deleted")?;
    assert!(kept["metadata"]["deletionTimestamp"].is_null());
    Ok(())
}

#[tokio::test]
async fn deleted_session_terminates_within_the_grace_period_given() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let provider = provider(&fake)?;
    let spec = booked("session-b-2320", WorkloadKind::Session, "b-2320")?;
    provider.create_workload(&spec).await?;

    provider
        .delete_workload(&spec.namespace, &spec.name, Duration::from_secs(300))
        .await?;

    let pod = fake
        .object(Kind::Pod, NAMESPACE, "session-b-2320")
        .ok_or("the pod vanished before its grace period")?;
    assert_eq!(pod["metadata"]["deletionGracePeriodSeconds"], 300);
    let read = provider.workload(&spec.namespace, &spec.name).await?;
    assert_eq!(
        read.map(|workload| workload.phase),
        Some(WorkloadPhase::Terminating)
    );
    Ok(())
}

#[tokio::test]
async fn deleted_job_is_gone_and_its_pod_stops_within_the_grace_period() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let provider = provider(&fake)?;
    let spec = booked("finetune-b-2321", WorkloadKind::BatchJob, "b-2321")?;
    provider.create_workload(&spec).await?;

    provider
        .delete_workload(&spec.namespace, &spec.name, Duration::from_secs(120))
        .await?;

    assert!(
        fake.object(Kind::Job, NAMESPACE, "finetune-b-2321")
            .is_none()
    );
    let pods = fake.pods_of_job(NAMESPACE, "finetune-b-2321");
    assert_eq!(pods.len(), 1);
    assert!(
        pods.iter()
            .all(|pod| pod["metadata"]["deletionGracePeriodSeconds"] == 120)
    );
    assert_eq!(provider.workload(&spec.namespace, &spec.name).await?, None);
    Ok(())
}

#[tokio::test]
async fn a_session_and_a_job_cannot_share_a_name() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let provider = provider(&fake)?;
    let session = booked("b-2330", WorkloadKind::Session, "b-2330")?;
    let job = booked("b-2330", WorkloadKind::BatchJob, "b-2330")?;
    provider.create_workload(&session).await?;

    let refused = provider.create_workload(&job).await;

    assert_eq!(
        refused,
        Err(ComputeError::AlreadyExists {
            namespace: job.namespace,
            name: job.name
        })
    );
    assert!(fake.object(Kind::Job, NAMESPACE, "b-2330").is_none());
    Ok(())
}
