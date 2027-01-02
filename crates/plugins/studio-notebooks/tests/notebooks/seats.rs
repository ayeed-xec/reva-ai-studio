use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_notebooks::{LabPlan, PlannedSection};
use studio_plugin::{Clock, SystemClock};
use studio_ports::notebooks::StopReason;
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use studio_ports::seats::{SeatEvent, SeatState, SeatTurn, SeatView, Seats, SeatsError};
use time::{Duration, OffsetDateTime};
use url::Url;
use uuid::Uuid;

use crate::support::{BATCH, CHOICE, Failure, Studio, TestResult, studio_seated};

#[derive(Default)]
struct Seat {
    view: SeatView,
    gave_back: bool,
    unreadable: Option<Uuid>,
    events: Vec<(Uuid, SeatEvent)>,
}

#[derive(Default)]
struct FakeSeats(Mutex<Seat>);

impl FakeSeats {
    fn with<T>(&self, change: impl FnOnce(&mut Seat) -> T) -> T {
        change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[async_trait]
impl Seats for FakeSeats {
    async fn seen(&self, _: Uuid, _: Uuid, _: OffsetDateTime) -> Result<SeatView, SeatsError> {
        Ok(self.with(|seat| seat.view.clone()))
    }

    async fn holds_active(
        &self,
        person: Uuid,
        _: Uuid,
        _: OffsetDateTime,
    ) -> Result<bool, SeatsError> {
        if self.with(|seat| seat.unreadable == Some(person)) {
            return Err(SeatsError("the seat row is broken".to_owned()));
        }
        Ok(self.with(|seat| {
            seat.view
                .turn
                .as_ref()
                .is_some_and(|turn| turn.state == SeatState::Active)
        }))
    }

    async fn give_back(&self, _: Uuid, _: Uuid, _: OffsetDateTime) -> Result<bool, SeatsError> {
        Ok(self.with(|seat| {
            let had = seat.view.turn.take().is_some();
            seat.gave_back = had;
            had
        }))
    }

    async fn wait(&self, _: Uuid, _: Uuid, _: OffsetDateTime) -> Result<bool, SeatsError> {
        Ok(self.with(|seat| {
            seat.view.waiting = true;
            true
        }))
    }

    async fn record(
        &self,
        turn: Uuid,
        event: SeatEvent,
        _: OffsetDateTime,
    ) -> Result<(), SeatsError> {
        self.with(|seat| seat.events.push((turn, event)));
        Ok(())
    }
}

fn now() -> OffsetDateTime {
    SystemClock.now()
}

const TURN: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0041);

fn active() -> SeatView {
    let now = now();
    SeatView {
        turn: Some(SeatTurn {
            id: TURN,
            starts_at: now - Duration::minutes(1),
            ends_at: now + Duration::minutes(29),
            state: SeatState::Active,
            gpu_gb: 6,
        }),
        lab_ends_at: Some(now + Duration::hours(2)),
        waiting: false,
        notice_minutes: 5,
        editable_on_cpu_until_due: true,
    }
}

fn hub() -> Result<Option<Url>, url::ParseError> {
    Ok(Some(Url::parse("http://127.0.0.1:9/jupyter/")?))
}

fn enrolled(studio: &Studio) {
    studio.roster.enrol(
        BatchId::from_uuid(BATCH),
        RosterEntry {
            roll_number: "R1".to_owned(),
            display_name: "Asha Rao".to_owned(),
            email: "asha@example.org".to_owned(),
            person: Some(PersonId::from_uuid(studio.student.user().as_uuid())),
        },
    );
}

async fn seated(
    view: SeatView,
    plan: Option<LabPlan>,
) -> Result<(Studio, Arc<FakeSeats>), Failure> {
    let seats = Arc::new(FakeSeats::default());
    seats.with(|seat| seat.view = view);
    let studio = studio_seated(
        hub()?,
        true,
        Vec::new(),
        Some(seats.clone()),
        plan.map(|plan| (CHOICE, plan)),
    )
    .await?;
    enrolled(&studio);
    Ok((studio, seats))
}

async fn post(
    studio: &Studio,
    path: &str,
    body: Option<&Value>,
) -> Result<(StatusCode, Value), Failure> {
    let reply = studio.call(Method::POST, path, body).await?;
    let json = if reply.text.is_empty() {
        Value::Null
    } else {
        reply.json()?
    };
    Ok((reply.status, json))
}

#[tokio::test]
async fn no_seat_no_gpu_start() -> TestResult {
    let (studio, _) = seated(SeatView::default(), None).await?;
    let (status, body) = post(
        &studio,
        &format!("/api/notebooks/labs/{CHOICE}/start"),
        Some(&json!({ "runtime": "gpu" })),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "no_gpu_seat");
    assert!(studio.hub.running_spec(&studio.hub_user()?).is_none());
    let (cpu, _) = post(
        &studio,
        &format!("/api/notebooks/labs/{CHOICE}/start"),
        Some(&json!({ "runtime": "cpu_server" })),
    )
    .await?;
    assert_eq!(cpu, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn the_same_notebook_switches_to_gpu_for_the_turn_and_back_to_cpu_after() -> TestResult {
    let (studio, seats) = seated(active(), None).await?;
    let (status, _) = post(
        &studio,
        &format!("/api/notebooks/labs/{CHOICE}/start"),
        Some(&json!({ "runtime": "cpu_server" })),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let user = studio.hub_user()?;
    assert_eq!(
        studio.hub.running_spec(&user).and_then(|spec| spec.gpu_gb),
        None
    );

    let (status, seat) = post(&studio, &format!("/api/notebooks/labs/{CHOICE}/seat"), None).await?;
    assert_eq!(status, StatusCode::OK, "{seat}");
    assert_eq!(seat["phase"], "active");
    assert_eq!(seat["switched"], "to_gpu");
    let spec = studio.hub.running_spec(&user).ok_or("no server")?;
    assert_eq!(spec.gpu_gb, Some(6));
    assert_eq!(
        spec.execution_timeout_seconds.map(std::num::NonZero::get),
        Some(1800)
    );
    assert!(spec.bundle.is_some());

    let (status, given) = post(
        &studio,
        &format!("/api/notebooks/labs/{CHOICE}/seat/give-back"),
        None,
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{given}");
    assert!(seats.with(|seat| seat.gave_back));
    assert_eq!(given["switched"], "to_cpu");
    assert_eq!(
        studio.hub.running_spec(&user).and_then(|spec| spec.gpu_gb),
        None
    );
    let (again, _) = post(
        &studio,
        &format!("/api/notebooks/labs/{CHOICE}/seat/give-back"),
        None,
    )
    .await?;
    assert_eq!(again, StatusCode::CONFLICT);
    Ok(())
}

#[tokio::test]
async fn too_much_gpu_memory_stops_only_this_student_with_a_clear_message() -> TestResult {
    let (studio, seats) = seated(active(), None).await?;
    post(
        &studio,
        &format!("/api/notebooks/labs/{CHOICE}/start"),
        Some(&json!({ "runtime": "gpu" })),
    )
    .await?;
    let user = studio.hub_user()?;
    assert_eq!(
        studio.hub.running_spec(&user).and_then(|spec| spec.gpu_gb),
        Some(6)
    );
    studio.hub.kill(&user, StopReason::OutOfMemory)?;

    let (status, seat) = post(&studio, &format!("/api/notebooks/labs/{CHOICE}/seat"), None).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seat["stopped"], "memory_exceeded");
    assert!(
        seat["message"]
            .as_str()
            .is_some_and(|message| message.contains("only your notebook"))
    );
    assert_eq!(
        seats.with(|seat| seat.events.clone()),
        [(TURN, SeatEvent::MemoryExceeded)]
    );
    let open: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notebooks_gpu_sessions WHERE stopped_at IS NULL")
            .fetch_one(studio.database.db().pool())
            .await?;
    assert_eq!(open, 0);
    Ok(())
}

#[tokio::test]
async fn after_the_lab_work_stays_editable_on_cpu_until_the_due_date_only() -> TestResult {
    let ended = SeatView {
        lab_ends_at: Some(now() - Duration::hours(1)),
        editable_on_cpu_until_due: true,
        ..SeatView::default()
    };
    let due = |at: OffsetDateTime| LabPlan {
        version: 1,
        assignment: None,
        due_at: Some(at),
        experiments: Vec::new(),
    };
    let (late, _) = seated(ended.clone(), Some(due(now() - Duration::minutes(1)))).await?;
    let opened = late
        .call(Method::GET, &format!("/api/notebooks/labs/{CHOICE}"), None)
        .await?;
    assert_eq!(opened.status, StatusCode::OK);
    let (_, seat) = post(&late, &format!("/api/notebooks/labs/{CHOICE}/seat"), None).await?;
    assert_eq!(seat["editable"], false);
    let (refused, body) = post(
        &late,
        &format!("/api/notebooks/labs/{CHOICE}/start"),
        Some(&json!({ "runtime": "cpu_server" })),
    )
    .await?;
    assert_eq!(refused, StatusCode::CONFLICT, "{body}");
    drop(late);

    let (studio, _) = seated(ended, Some(due(now() + Duration::days(3)))).await?;
    let opened = studio
        .call(Method::GET, &format!("/api/notebooks/labs/{CHOICE}"), None)
        .await?;
    assert_eq!(opened.status, StatusCode::OK);
    let (_, seat) = post(&studio, &format!("/api/notebooks/labs/{CHOICE}/seat"), None).await?;
    assert_eq!(seat["phase"], "ended");
    assert_eq!(seat["editable"], true);
    assert_eq!(seat["practice_requests"], "/planner/practice");
    let (gpu, _) = post(
        &studio,
        &format!("/api/notebooks/labs/{CHOICE}/start"),
        Some(&json!({ "runtime": "gpu" })),
    )
    .await?;
    assert_eq!(gpu, StatusCode::CONFLICT);
    let (cpu, _) = post(
        &studio,
        &format!("/api/notebooks/labs/{CHOICE}/start"),
        Some(&json!({ "runtime": "cpu_server" })),
    )
    .await?;
    assert_eq!(cpu, StatusCode::OK);
    Ok(())
}

async fn experiment(studio: &Studio, id: Uuid, title: &str, position: i32) -> TestResult {
    let pool = studio.database.db().pool();
    let mut work = pool.begin().await?;
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *work)
        .await?;
    sqlx::query(
        "INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, device, minutes) \
         VALUES ($1, $2, 1, $3, $4, 'cpu', 20)",
    )
    .bind(id)
    .bind(CHOICE)
    .bind(position)
    .bind(title)
    .execute(&mut *work)
    .await?;
    work.commit().await?;
    Ok(())
}

#[tokio::test]
async fn opening_the_lab_binds_one_headed_section_per_experiment_on_the_server() -> TestResult {
    let (load, train) = (Uuid::now_v7(), Uuid::now_v7());
    let plan = LabPlan {
        version: 1,
        assignment: None,
        due_at: None,
        experiments: [(train, "Train", 1, true), (load, "Load data", 0, false)]
            .into_iter()
            .map(|(experiment, title, position, gpu)| PlannedSection {
                experiment,
                position,
                title: title.to_owned(),
                aim: String::new(),
                instructions: String::new(),
                gpu,
            })
            .collect(),
    };
    let (studio, _) = seated(SeatView::default(), Some(plan)).await?;
    experiment(&studio, load, "Load data", 0).await?;
    experiment(&studio, train, "Train", 1).await?;

    let reply = studio
        .call(Method::GET, &format!("/api/notebooks/labs/{CHOICE}"), None)
        .await?;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let page = reply.json()?;
    assert_eq!(page["sections"][0]["heading"], "Experiment 1: Load data");
    assert_eq!(page["sections"][1]["heading"], "Experiment 2: Train");
    assert_eq!(page["gpu_follows_turns"], true);
    let cells = page["starter_notebook"]["cells"]
        .as_array()
        .map_or(0, Vec::len);
    assert_eq!(cells, 5);
    let bound: Vec<Uuid> = sqlx::query_scalar(
        "SELECT s.experiment_id FROM notebooks_sections s \
         JOIN notebooks_lab_notebooks n ON n.id = s.notebook_id \
         WHERE n.user_id = $1 AND n.lab_id = $2 ORDER BY s.position",
    )
    .bind(studio.student.user().as_uuid())
    .bind(CHOICE)
    .fetch_all(studio.database.db().pool())
    .await?;
    assert_eq!(bound, [load, train]);
    Ok(())
}

async fn reap(studio: &Studio) -> Result<(), Failure> {
    let job = studio
        .jobs
        .iter()
        .find(|job| job.kind() == "notebooks.reap_gpu")
        .ok_or("no GPU reaper job")?;
    job.run(json!({}), studio.state.clone())
        .await
        .map_err(|error| format!("{error:?}"))?;
    Ok(())
}

async fn open_gpu(studio: &Studio) -> Result<i64, Failure> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM notebooks_gpu_sessions WHERE stopped_at IS NULL")
            .fetch_one(studio.database.db().pool())
            .await?,
    )
}

async fn on_gpu(studio: &Studio) -> Result<(), Failure> {
    let (started, _) = post(
        studio,
        &format!("/api/notebooks/labs/{CHOICE}/start"),
        Some(&json!({ "runtime": "cpu_server" })),
    )
    .await?;
    assert_eq!(started, StatusCode::OK);
    let (status, seat) = post(studio, &format!("/api/notebooks/labs/{CHOICE}/seat"), None).await?;
    assert_eq!(status, StatusCode::OK, "{seat}");
    assert_eq!(seat["switched"], "to_gpu");
    assert_eq!(open_gpu(studio).await?, 1);
    reap(studio).await?;
    assert_eq!(open_gpu(studio).await?, 1);
    Ok(())
}

#[tokio::test]
async fn a_student_who_stops_polling_loses_the_gpu_when_the_turn_ends() -> TestResult {
    let (studio, seats) = seated(active(), None).await?;
    on_gpu(&studio).await?;
    seats.with(|seat| {
        if let Some(turn) = seat.view.turn.as_mut() {
            turn.state = SeatState::Planned;
            turn.starts_at = now() + Duration::hours(1);
            turn.ends_at = now() + Duration::hours(2);
        }
    });
    reap(&studio).await?;
    assert_eq!(open_gpu(&studio).await?, 0);
    assert!(studio.hub.running_spec(&studio.hub_user()?).is_none());
    Ok(())
}

#[tokio::test]
async fn a_student_who_stops_polling_loses_the_gpu_when_the_seat_is_given_away() -> TestResult {
    let (studio, seats) = seated(active(), None).await?;
    on_gpu(&studio).await?;
    seats.with(|seat| seat.view.turn = None);
    reap(&studio).await?;
    assert_eq!(open_gpu(&studio).await?, 0);
    assert!(studio.hub.running_spec(&studio.hub_user()?).is_none());
    Ok(())
}

#[tokio::test]
async fn a_two_slot_turn_starts_the_gpu_with_both_slots() -> TestResult {
    let mut view = active();
    if let Some(turn) = view.turn.as_mut() {
        turn.gpu_gb = 12;
    }
    let (studio, _) = seated(view, None).await?;
    on_gpu(&studio).await?;
    let spec = studio
        .hub
        .running_spec(&studio.hub_user()?)
        .ok_or("no server")?;
    assert_eq!(spec.gpu_gb, Some(12));
    Ok(())
}

#[tokio::test]
async fn one_student_whose_seat_cannot_be_read_does_not_keep_the_others_on_a_gpu() -> TestResult {
    let (studio, seats) = seated(active(), None).await?;
    on_gpu(&studio).await?;
    seats.with(|seat| {
        seat.view.turn = None;
        seat.unreadable = Some(Uuid::nil());
    });
    let pool = studio.database.db().pool();
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, 'Broken row')")
        .bind(Uuid::nil())
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO notebooks_gpu_sessions
         SELECT (jsonb_populate_record(s, jsonb_build_object(
                    'id', gen_random_uuid(), 'user_id', $1::uuid,
                    'started_at', s.started_at - interval '1 hour'))).*
         FROM notebooks_gpu_sessions s",
    )
    .bind(Uuid::nil())
    .execute(pool)
    .await?;
    assert_eq!(open_gpu(&studio).await?, 2);

    reap(&studio).await?;

    assert_eq!(open_gpu(&studio).await?, 1);
    assert!(studio.hub.running_spec(&studio.hub_user()?).is_none());
    Ok(())
}
