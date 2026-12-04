use std::collections::BTreeMap;
use std::error::Error;
use std::num::NonZeroU32;

use studio_booking::domain::drift::Drift;
use studio_booking::domain::names::{Pool, SliceId};
use studio_booking::reconcile;
use studio_booking::service::{self, HolderAction};
use studio_compute::labels::Labels;
use studio_compute::names::{
    ImageRef, LabelKey, LabelValue, Namespace, ResourceName, WorkloadName,
};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::{GpuRequest, WorkloadKind, WorkloadSpec};
use studio_ports::gpu::NodeName;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::support::{
    RESEARCH_NODE, RESEARCH_RESOURCE, SESSIONS, STUDENT_NODE, STUDENT_RESOURCE, Studio, TestResult,
    at,
};

fn stray(name: &str, labels: Labels) -> Result<WorkloadSpec, Box<dyn Error>> {
    Ok(WorkloadSpec {
        namespace: Namespace::new(SESSIONS)?,
        name: WorkloadName::new(name)?,
        kind: WorkloadKind::BatchJob,
        image: ImageRef::new("registry.example.org/research/train:3")?,
        command: vec!["python".to_owned(), "train.py".to_owned()],
        labels,
        gpu: Some(GpuRequest {
            resource: ResourceName::new(RESEARCH_RESOURCE)?,
            count: NonZeroU32::MIN,
        }),
        pinned_node: Some(NodeName::new(RESEARCH_NODE)?),
        memory_mib: NonZeroU32::MIN.saturating_add(8_191),
        env: BTreeMap::new(),
        volumes: Vec::new(),
        deadline: None,
    })
}

fn slices(ids: &[&str]) -> Result<Vec<SliceId>, Box<dyn Error>> {
    Ok(ids
        .iter()
        .map(|id| SliceId::new(*id))
        .collect::<Result<_, _>>()?)
}

#[tokio::test]
async fn a_pod_on_a_slice_with_no_booking_appears_as_drift_and_is_not_deleted() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let desk = studio.desk();
    let workload = stray("manual-train", Labels::new())?;
    studio.compute.create_workload(&workload).await?;

    let first = reconcile::reconcile(&desk, studio.pool(), studio.now()).await?;
    studio.move_to(at(9, 1));
    studio_booking::clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;
    let second = reconcile::reconcile(&desk, studio.pool(), studio.now()).await?;
    let (first_seen, last_seen): (OffsetDateTime, OffsetDateTime) =
        sqlx::query_as("SELECT first_seen_at, last_seen_at FROM booking_drift")
            .fetch_one(studio.pool())
            .await?;

    let expected = Drift::UnbookedWorkload {
        namespace: workload.namespace.clone(),
        name: workload.name.clone(),
        node: Some(NodeName::new(RESEARCH_NODE)?),
        resource: ResourceName::new(RESEARCH_RESOURCE)?,
        slices: slices(&["R1", "R2"])?,
    };
    assert_eq!(first, std::slice::from_ref(&expected));
    assert_eq!(second, [expected]);
    assert_eq!(studio.compute.deletions(), []);
    assert!(
        studio
            .compute
            .workload(&workload.namespace, &workload.name)
            .await?
            .is_some()
    );
    assert_eq!((first_seen, last_seen), (at(9, 0), at(9, 1)));
    Ok(())
}

#[tokio::test]
async fn a_pod_naming_a_booking_the_studio_never_made_is_drift() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let labels = Labels::new().with(
        LabelKey::new("studio.reva.edu.in/booking")?,
        LabelValue::new(Uuid::now_v7().simple().to_string())?,
    );
    studio
        .compute
        .create_workload(&stray("copied-session", labels)?)
        .await?;

    let drift = reconcile::reconcile(&studio.desk(), studio.pool(), studio.now()).await?;

    assert!(matches!(
        drift.as_slice(),
        [Drift::UnbookedWorkload { name, .. }] if name.as_str() == "copied-session"
    ));
    assert_eq!(studio.compute.deletions(), []);
    Ok(())
}

#[tokio::test]
async fn a_running_queued_experiment_on_a_slice_is_not_drift() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let labels = Labels::new().with(
        LabelKey::new("studio.reva.edu.in/experiment")?,
        LabelValue::new(Uuid::now_v7().to_string())?,
    );
    let mut queued = stray("experiment-0193-1", labels)?;
    queued.pinned_node = None;
    studio.compute.create_workload(&queued).await?;
    studio
        .compute
        .create_workload(&stray("manual-train", Labels::new())?)
        .await?;

    let drift = reconcile::reconcile(&studio.desk(), studio.pool(), studio.now()).await?;

    assert!(matches!(
        drift.as_slice(),
        [Drift::UnbookedWorkload { name, .. }] if name.as_str() == "manual-train"
    ));
    Ok(())
}

#[tokio::test]
async fn slices_the_cluster_does_not_advertise_are_reported() -> TestResult {
    let studio = Studio::new(&["S1", "S2", "S3", "S4"], 2).await?;

    let drift = reconcile::reconcile(&studio.desk(), studio.pool(), studio.now()).await?;

    assert_eq!(
        drift,
        [Drift::UnadvertisedSlices {
            node: NodeName::new(STUDENT_NODE)?,
            resource: ResourceName::new(STUDENT_RESOURCE)?,
            advertised: 2,
            slices: slices(&["S1", "S2", "S3", "S4"])?,
        }]
    );
    Ok(())
}

#[tokio::test]
async fn a_booked_session_is_not_drift() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let desk = studio.desk();
    let diya = studio.person("Diya Patel", Pool::Student).await?;
    let booking = service::book(
        &desk,
        studio.pool(),
        diya,
        Pool::Student,
        at(10, 0),
        studio.now(),
    )
    .await?;
    studio.move_to(at(10, 1));
    service::act(
        &desk,
        studio.pool(),
        diya,
        Pool::Student,
        booking.id,
        HolderAction::CheckIn,
        studio.now(),
    )
    .await?;

    let drift = reconcile::reconcile(&desk, studio.pool(), studio.now()).await?;

    assert_eq!(drift, []);
    Ok(())
}

#[tokio::test]
async fn slices_removed_from_configuration_leave_service_but_keep_their_history() -> TestResult {
    let studio = Studio::with_student_slices(&["S3", "S4"]).await?;
    let mut desk = studio.desk();
    desk.settings
        .slices
        .retain(|slice| slice.id.as_str() != "S4");

    reconcile::seed_slices(&desk, studio.pool(), studio.now()).await?;
    let in_service: Vec<String> =
        sqlx::query_scalar("SELECT id FROM booking_slices WHERE in_service ORDER BY id")
            .fetch_all(studio.pool())
            .await?;
    let all: i64 = sqlx::query_scalar("SELECT count(*) FROM booking_slices")
        .fetch_one(studio.pool())
        .await?;

    assert_eq!(in_service, ["R1", "R2", "S3", "T0"]);
    assert_eq!(all, 5);
    Ok(())
}

#[tokio::test]
async fn a_namespace_the_studio_may_not_read_is_reported_and_the_check_still_finishes() -> TestResult
{
    let studio = Studio::reconciling_also("reva-inference").await?;
    let desk = studio.desk();
    studio
        .compute
        .create_workload(&stray("manual-train", Labels::new())?)
        .await?;

    let drift = reconcile::reconcile(&desk, studio.pool(), studio.now()).await?;

    assert_eq!(drift.len(), 1);
    let unread = desk.last_check.unread();
    assert_eq!(unread.len(), 1);
    assert_eq!(unread[0].namespace.as_str(), "reva-inference");
    assert!(unread[0].reason.contains("namespace `reva-inference`"));
    let checks: i64 = sqlx::query_scalar("SELECT count(*) FROM booking_reconciliations")
        .fetch_one(studio.pool())
        .await?;
    assert_eq!(checks, 1);
    Ok(())
}
