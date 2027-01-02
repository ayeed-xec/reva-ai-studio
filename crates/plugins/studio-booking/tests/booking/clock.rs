use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::time::Duration;

use studio_booking::clock::{self, ClockRun};
use studio_booking::domain::lifecycle::{Session, Stage};
use studio_booking::domain::names::{BookingId, Minutes, Pool};
use studio_booking::error::BookingError;
use studio_booking::service::{self, HolderAction};
use studio_booking::sessions::workload_name;
use studio_compute::fakes::Deletion;
use studio_compute::labels::Labels;
use studio_compute::names::{
    ImageRef, LabelKey, LabelValue, Namespace, ResourceName, WorkloadName,
};
use studio_compute::provider::{ComputeError, ComputeProvider};
use studio_compute::workload::{WorkloadKind, WorkloadPhase, WorkloadSpec};
use studio_plugin::UserId;
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::metrics::{GpuMetric, Point};
use time::OffsetDateTime;

use crate::support::{SESSIONS, STUDENT_NODE, STUDENT_RESOURCE, Studio, TestResult, at};

async fn held_slot(
    studio: &Studio,
    booking: BookingId,
) -> Result<(String, OffsetDateTime, OffsetDateTime), sqlx::Error> {
    sqlx::query_as("SELECT slice_id, starts_at, ends_at FROM booking_bookings WHERE id = $1")
        .bind(booking.as_uuid())
        .fetch_one(studio.pool())
        .await
}

#[tokio::test]
async fn releases_slot_when_holder_misses_check_in_and_offers_it_to_standby() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let desk = studio.desk();
    let karthik = studio.person("Karthik Nair", Pool::Student).await?;
    let meera = studio.person("Meera Iyer", Pool::Student).await?;
    let booking = service::book(
        &desk,
        studio.pool(),
        karthik,
        Pool::Student,
        at(10, 0),
        studio.now(),
    )
    .await?;
    let waiting =
        service::join_standby(&desk, studio.pool(), meera, Pool::Student, studio.now()).await?;

    studio.move_to(at(10, 14));
    let before = clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;
    studio.move_to(at(10, 15));
    let after = clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;

    assert_eq!((before.released, after.released), (0, 1));
    assert_eq!(studio.state_of(booking.id).await?, "released");
    assert_eq!(studio.state_of(waiting.id).await?, "confirmed");
    assert_eq!(
        held_slot(&studio, waiting.id).await?,
        ("S3".to_owned(), at(10, 15), at(12, 0))
    );

    studio.move_to(at(10, 20));
    let offered = service::act(
        &desk,
        studio.pool(),
        meera,
        Pool::Student,
        waiting.id,
        HolderAction::CheckIn,
        studio.now(),
    )
    .await?;
    assert!(matches!(offered.stage, Stage::Active(..)));
    Ok(())
}

#[tokio::test]
async fn reclaims_a_session_idle_for_twenty_minutes_and_charges_the_minutes_held() -> TestResult {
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
    studio.move_to(at(10, 0));
    check_in(&studio, diya, booking.id).await?;
    let device = GpuDevice::mig(NodeName::new(STUDENT_NODE)?, 1, 1);
    studio.metrics.record_gpu(
        &device,
        GpuMetric::Utilisation,
        (0..=40).map(|minute| Point {
            at: at(10, minute),
            value: if minute <= 5 { 85.0 } else { 1.0 },
        }),
    );

    studio.move_to(at(10, 25));
    let nineteen_idle = clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;
    studio.move_to(at(10, 26));
    let twenty_idle = clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;

    assert_eq!((nineteen_idle.reclaimed, twenty_idle.reclaimed), (0, 1));
    assert_eq!(studio.state_of(booking.id).await?, "reclaimed");
    assert_eq!(
        studio.compute.deletions(),
        [Deletion {
            namespace: Namespace::new(SESSIONS)?,
            name: workload_name(booking.id)?,
            grace: Duration::from_secs(120),
        }]
    );
    assert_eq!(studio.grants.charged(booking.id), Some(Minutes::new(26)));
    Ok(())
}

#[tokio::test]
async fn check_in_starts_a_labelled_session_pinned_to_the_slice() -> TestResult {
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

    studio.move_to(at(10, 4));
    let active = check_in(&studio, diya, booking.id).await?;
    let spec = studio
        .compute
        .workload(&Namespace::new(SESSIONS)?, &workload_name(booking.id)?)
        .await?
        .map(|workload| workload.spec);

    assert!(matches!(
        active,
        Stage::Active(_, Session { started_at: Some(started), .. }) if started == at(10, 4)
    ));
    let labels: Vec<(String, String)> = spec
        .iter()
        .flat_map(|spec| spec.labels.iter())
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
    assert_eq!(
        labels,
        [
            (
                "studio.reva.edu.in/booking".to_owned(),
                booking.id.to_string()
            ),
            (
                "studio.reva.edu.in/user".to_owned(),
                diya.as_uuid().simple().to_string()
            ),
        ]
    );
    assert_eq!(
        spec.as_ref()
            .and_then(|spec| spec.gpu.as_ref())
            .map(|gpu| gpu.resource.clone()),
        Some(ResourceName::new(STUDENT_RESOURCE)?)
    );
    assert_eq!(
        spec.and_then(|spec| spec.pinned_node),
        Some(NodeName::new(STUDENT_NODE)?)
    );
    Ok(())
}

#[tokio::test]
async fn completes_at_the_slot_boundary_and_charges_every_minute_held() -> TestResult {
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
    studio.move_to(at(10, 3));
    check_in(&studio, diya, booking.id).await?;

    studio.move_to(at(11, 59));
    let running = clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;
    studio.move_to(at(12, 0));
    let ended = clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;

    assert_eq!((running.completed, ended.completed), (0, 1));
    assert_eq!(ended.sessions_stopped, 1);
    assert_eq!(studio.state_of(booking.id).await?, "completed");
    assert_eq!(studio.grants.charged(booking.id), Some(Minutes::new(117)));
    Ok(())
}

#[tokio::test]
async fn an_ended_booking_stops_every_workload_labelled_with_it() -> TestResult {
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
    studio.move_to(at(10, 3));
    check_in(&studio, diya, booking.id).await?;
    let run = WorkloadName::new("finetune-0190d1a0")?;
    studio
        .compute
        .create_workload(&WorkloadSpec {
            namespace: Namespace::new(SESSIONS)?,
            name: run.clone(),
            kind: WorkloadKind::BatchJob,
            image: ImageRef::new("registry.example/reva-train:1")?,
            command: Vec::new(),
            labels: Labels::new().with(
                LabelKey::new("studio.reva.edu.in/booking")?,
                LabelValue::new(booking.id.as_uuid().to_string())?,
            ),
            gpu: None,
            pinned_node: None,
            memory_mib: NonZeroU32::MIN,
            env: BTreeMap::new(),
            volumes: Vec::new(),
            deadline: None,
        })
        .await?;

    studio.move_to(at(12, 0));
    clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;

    assert!(
        studio
            .compute
            .deletions()
            .iter()
            .any(|deletion| deletion.name == run)
    );
    assert!(
        studio
            .compute
            .workload(&Namespace::new(SESSIONS)?, &run)
            .await?
            .is_none()
    );
    Ok(())
}

#[tokio::test]
async fn hours_charged_equal_minutes_held_when_the_holder_releases_early() -> TestResult {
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
    studio.move_to(at(10, 3));
    check_in(&studio, diya, booking.id).await?;

    studio.move_to(at(10, 50));
    let released = service::act(
        &desk,
        studio.pool(),
        diya,
        Pool::Student,
        booking.id,
        HolderAction::Release,
        studio.now(),
    )
    .await?;
    let held: Option<i32> =
        sqlx::query_scalar("SELECT minutes_held FROM booking_bookings WHERE id = $1")
            .bind(booking.id.as_uuid())
            .fetch_one(studio.pool())
            .await?;

    assert!(released.charged);
    assert_eq!(held, Some(47));
    assert_eq!(studio.grants.charged(booking.id), Some(Minutes::new(47)));
    assert_eq!(studio.compute.deletions().len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_session_the_cluster_could_not_start_at_check_in_is_started_by_the_clock() -> TestResult {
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
    for _ in 0..2 {
        studio
            .compute
            .faults()
            .fail_next_call(ComputeError::Unavailable("connection refused".to_owned()));
    }

    studio.move_to(at(10, 0));
    let checked_in = check_in(&studio, diya, booking.id).await?;
    studio.move_to(at(10, 1));
    let run = clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;
    studio.move_to(at(10, 31));
    service::act(
        &desk,
        studio.pool(),
        diya,
        Pool::Student,
        booking.id,
        HolderAction::Release,
        studio.now(),
    )
    .await?;

    assert!(matches!(
        checked_in,
        Stage::Active(
            _,
            Session {
                started_at: None,
                ..
            }
        )
    ));
    assert_eq!(run.sessions_started, 1);
    assert_eq!(studio.grants.charged(booking.id), Some(Minutes::new(30)));
    Ok(())
}

async fn check_in(
    studio: &Studio,
    holder: studio_plugin::UserId,
    booking: BookingId,
) -> Result<Stage, studio_booking::error::BookingError> {
    service::act(
        &studio.desk(),
        studio.pool(),
        holder,
        Pool::Student,
        booking,
        HolderAction::CheckIn,
        studio.now(),
    )
    .await
    .map(|booking| booking.stage)
}

async fn book_and_check_in(
    studio: &Studio,
    minute: u8,
) -> Result<(UserId, BookingId), Box<dyn std::error::Error>> {
    let diya = studio.person("Diya Patel", Pool::Student).await?;
    let booking = service::book(
        &studio.desk(),
        studio.pool(),
        diya,
        Pool::Student,
        at(10, 0),
        studio.now(),
    )
    .await?;
    studio.move_to(at(10, minute));
    check_in(studio, diya, booking.id).await?;
    Ok((diya, booking.id))
}

fn set_session(studio: &Studio, booking: BookingId, phase: WorkloadPhase) -> TestResult {
    let found =
        studio
            .compute
            .set_phase(&Namespace::new(SESSIONS)?, &workload_name(booking)?, phase);
    assert!(found);
    Ok(())
}

async fn tick(studio: &Studio, hour: u8, minute: u8) -> Result<ClockRun, BookingError> {
    studio.move_to(at(hour, minute));
    clock::apply_time_rules(&studio.desk(), studio.pool(), studio.now()).await
}

async fn release(studio: &Studio, holder: UserId, booking: BookingId) -> Result<(), BookingError> {
    service::act(
        &studio.desk(),
        studio.pool(),
        holder,
        Pool::Student,
        booking,
        HolderAction::Release,
        studio.now(),
    )
    .await
    .map(|_| ())
}

async fn minutes_held(studio: &Studio, booking: BookingId) -> Result<Option<i32>, sqlx::Error> {
    sqlx::query_scalar("SELECT minutes_held FROM booking_bookings WHERE id = $1")
        .bind(booking.as_uuid())
        .fetch_one(studio.pool())
        .await
}

#[tokio::test]
async fn a_pending_session_is_not_started_or_charged_until_its_pod_runs() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    studio
        .compute
        .start_new_workloads_as(WorkloadPhase::Pending);
    let (diya, booking) = book_and_check_in(&studio, 0).await?;

    let waiting = tick(&studio, 10, 10).await?;
    set_session(&studio, booking, WorkloadPhase::Running)?;
    let running = tick(&studio, 10, 20).await?;
    studio.move_to(at(10, 50));
    release(&studio, diya, booking).await?;

    assert_eq!((waiting.sessions_started, running.sessions_started), (0, 1));
    assert_eq!(studio.grants.charged(booking), Some(Minutes::new(30)));
    Ok(())
}

#[tokio::test]
async fn a_session_still_pending_when_the_booking_ends_is_charged_nothing() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    studio
        .compute
        .start_new_workloads_as(WorkloadPhase::Pending);
    let (_, booking) = book_and_check_in(&studio, 5).await?;

    tick(&studio, 11, 0).await?;
    let ended = tick(&studio, 12, 0).await?;

    assert_eq!(ended.completed, 1);
    assert_eq!(studio.state_of(booking).await?, "completed");
    assert_eq!(minutes_held(&studio, booking).await?, Some(0));
    assert_eq!(studio.grants.charged(booking), None);
    Ok(())
}

#[tokio::test]
async fn a_lost_session_is_started_again_and_the_time_it_was_down_is_not_charged() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let (diya, booking) = book_and_check_in(&studio, 0).await?;
    studio
        .compute
        .start_new_workloads_as(WorkloadPhase::Pending);
    set_session(
        &studio,
        booking,
        WorkloadPhase::Failed("the node running the pod stopped reporting its state".to_owned()),
    )?;

    let lost = tick(&studio, 10, 30).await?;
    let relaunched = studio
        .compute
        .workload(&Namespace::new(SESSIONS)?, &workload_name(booking)?)
        .await?
        .map(|workload| workload.phase);
    let still_down = tick(&studio, 10, 40).await?;
    set_session(&studio, booking, WorkloadPhase::Running)?;
    let back = tick(&studio, 10, 45).await?;
    studio.move_to(at(11, 0));
    release(&studio, diya, booking).await?;

    assert_eq!((lost.sessions_lost, still_down.sessions_lost), (1, 0));
    assert_eq!(back.sessions_restored, 1);
    assert_eq!(relaunched, Some(WorkloadPhase::Pending));
    assert_eq!(
        studio.compute.deletions().first(),
        Some(&Deletion {
            namespace: Namespace::new(SESSIONS)?,
            name: workload_name(booking)?,
            grace: Duration::ZERO,
        })
    );
    assert_eq!(studio.grants.charged(booking), Some(Minutes::new(45)));
    Ok(())
}

#[tokio::test]
async fn a_lost_session_that_never_comes_back_is_charged_only_up_to_the_loss() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let (_, booking) = book_and_check_in(&studio, 0).await?;
    studio
        .compute
        .start_new_workloads_as(WorkloadPhase::Pending);
    set_session(&studio, booking, WorkloadPhase::Succeeded)?;

    tick(&studio, 11, 0).await?;
    tick(&studio, 12, 0).await?;

    assert_eq!(minutes_held(&studio, booking).await?, Some(60));
    assert_eq!(studio.grants.charged(booking), Some(Minutes::new(60)));
    Ok(())
}

#[tokio::test]
async fn starting_a_session_again_replaces_a_failed_pod() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let (diya, booking) = book_and_check_in(&studio, 0).await?;
    set_session(
        &studio,
        booking,
        WorkloadPhase::Failed("OOMKilled".to_owned()),
    )?;

    studio.move_to(at(10, 3));
    service::act(
        &studio.desk(),
        studio.pool(),
        diya,
        Pool::Student,
        booking,
        HolderAction::StartSession,
        studio.now(),
    )
    .await?;
    let phase = studio
        .compute
        .workload(&Namespace::new(SESSIONS)?, &workload_name(booking)?)
        .await?
        .map(|workload| workload.phase);

    assert_eq!(phase, Some(WorkloadPhase::Running));
    assert_eq!(studio.compute.deletions().len(), 1);
    Ok(())
}

#[tokio::test]
async fn one_booking_that_cannot_be_released_does_not_stop_the_others() -> TestResult {
    let studio = Studio::with_student_slices(&["S3", "S4"]).await?;
    let desk = studio.desk();
    let mut bookings = Vec::new();
    for name in ["Karthik Nair", "Meera Iyer"] {
        let holder = studio.person(name, Pool::Student).await?;
        let booking = service::book(
            &desk,
            studio.pool(),
            holder,
            Pool::Student,
            at(10, 0),
            studio.now(),
        )
        .await?;
        bookings.push(booking.id);
    }
    let (broken, other) = (bookings[0], bookings[1]);
    sqlx::raw_sql(&format!(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'this row is broken'; END $$;
         CREATE TRIGGER refuse BEFORE UPDATE ON booking_bookings FOR EACH ROW
             WHEN (OLD.id = '{}') EXECUTE FUNCTION refuse();",
        broken.as_uuid()
    ))
    .execute(studio.pool())
    .await?;

    studio.move_to(at(10, 15));
    let run = clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;

    assert_eq!(run.released, 1);
    assert_eq!(studio.state_of(broken).await?, "confirmed");
    assert_eq!(studio.state_of(other).await?, "released");
    Ok(())
}
