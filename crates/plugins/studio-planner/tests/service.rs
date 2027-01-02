use std::collections::BTreeMap;
use std::error::Error;

use sqlx::PgPool;
use studio_db::TestDb;
use studio_planner::contract::{
    ApprovalMode, ApprovalRule, BlockRequest, DecideRequest, Decision, Kind, LabRequest,
    PersonalRequest, State, TurnState,
};
use studio_planner::error::PlannerError;
use studio_planner::service::{self, Actor, Ctx};
use studio_planner::settings::PlannerSettings;
use studio_server::planner::PlannerDirectory;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

fn at(text: &str) -> OffsetDateTime {
    OffsetDateTime::parse(text, &Rfc3339).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn ctx(pool: &PgPool) -> Ctx<'_> {
    Ctx {
        pool,
        directory: &PlannerDirectory,
    }
}

fn now() -> OffsetDateTime {
    at("2027-01-01T08:00:00Z")
}

struct World {
    database: TestDb,
    admin: Actor,
    mentor: Actor,
}

impl World {
    fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }
}

async fn person(pool: &PgPool, role: &str) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, 'Generated tester', $2)")
        .bind(id)
        .bind(format!("{}@example.org", id.simple()))
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, source)
         SELECT $1, $2, roles.id, 'global', 'admin' FROM roles WHERE roles.key = $3",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(role)
    .execute(pool)
    .await?;
    Ok(id)
}

async fn world() -> Result<World, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    for (gpu, index, role) in [
        ("lab-a", 0, "student_lab"),
        ("lab-b", 1, "student_lab"),
        ("research-a", 2, "research"),
    ] {
        sqlx::query("INSERT INTO planner_gpus (id, node, gpu_index, memory_gb, role) VALUES ($1, 'node-1', $2, 96, $3::planner_gpu_role)")
            .bind(gpu)
            .bind(index)
            .bind(role)
            .execute(pool)
            .await?;
        for share in 0..4 {
            sqlx::query("INSERT INTO planner_shares (id, gpu_id, share_index, memory_gb) VALUES ($1, $2, $3, 24)")
                .bind(format!("{gpu}-{share}"))
                .bind(gpu)
                .bind(share)
                .execute(pool)
                .await?;
        }
    }
    let admin = person(pool, "admin").await?;
    let mentor = person(pool, "faculty").await?;
    Ok(World {
        database,
        admin: Actor {
            id: admin,
            manager: true,
        },
        mentor: Actor {
            id: mentor,
            manager: false,
        },
    })
}

async fn batch(pool: &PgPool, students: &[Uuid]) -> Result<Uuid, sqlx::Error> {
    let cohort = Uuid::new_v4();
    sqlx::query("INSERT INTO people_cohorts (id, name, year_of_study) VALUES ($1, $2, 1)")
        .bind(cohort)
        .bind(format!("Batch {}", cohort.simple()))
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source)
         SELECT gen_random_uuid(), role_assignments.user_id, teacher.id, 'batch', $1, 'admin'
         FROM role_assignments
         JOIN roles ON roles.id = role_assignments.role_id AND roles.key = 'faculty'
         JOIN roles teacher ON teacher.key = 'batch_teacher'",
    )
    .bind(cohort)
    .execute(pool)
    .await?;
    for (index, student) in students.iter().enumerate() {
        sqlx::query(
            "INSERT INTO people_enrolments (id, cohort_id, roll_number, display_name, email)
             SELECT $1, $2, $3, 'Generated student', email FROM users WHERE id = $4",
        )
        .bind(Uuid::new_v4())
        .bind(cohort)
        .bind(format!("R{index:04}"))
        .bind(student)
        .execute(pool)
        .await?;
    }
    Ok(cohort)
}

async fn students(pool: &PgPool, count: usize) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut all = Vec::with_capacity(count);
    for _ in 0..count {
        all.push(person(pool, "student").await?);
    }
    Ok(all)
}

async fn lab(
    pool: &PgPool,
    author: Uuid,
    gpu_minutes: i32,
    memory_mb: Option<i32>,
) -> Result<(Uuid, i32), sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO labs_labs (id, slug, title, summary, created_by) VALUES ($1, $2, 'Generated lab', '', $3)")
        .bind(id)
        .bind(format!("L{}", &id.simple().to_string()[..12]))
        .bind(author)
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO labs_versions (lab_id, number, rung, runtime, memory_mb, input_tokens, output_tokens) VALUES ($1, 1, 'cpu_only', 'server', 4096, 1, 1)")
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, device, minutes) VALUES ($1, $2, 1, 0, 'Warm up', 'cpu', 20)")
        .bind(Uuid::new_v4())
        .bind(id)
        .execute(pool)
        .await?;
    let measured_at: Option<OffsetDateTime> = memory_mb.map(|_| now());
    sqlx::query("INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, device, minutes, measured_seconds, measured_memory_mb, measured_at) VALUES ($1, $2, 1, 1, 'Train', 'gpu', $3, $4, $5, $6)")
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(gpu_minutes)
        .bind(memory_mb.map(|_| 60))
        .bind(memory_mb)
        .bind(measured_at)
        .execute(pool)
        .await?;
    sqlx::query("UPDATE labs_versions SET published_at = now() WHERE lab_id = $1 AND number = 1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok((id, 1))
}

fn request(cohort: Uuid, lab: (Uuid, i32), starts_at: &str, minutes: u32) -> LabRequest {
    LabRequest {
        cohort_id: cohort,
        assignment_id: None,
        lab_id: lab.0,
        lab_version: lab.1,
        starts_at: at(starts_at),
        minutes,
        repeat_weeks: 0,
        plan: studio_planner::contract::PlanOverrides::default(),
    }
}

async fn live_turns(pool: &PgPool, reservation: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM planner_turns WHERE reservation_id = $1 AND state IN ('planned', 'notified', 'active')",
    )
    .bind(reservation)
    .fetch_one(pool)
    .await
}

async fn set_rule(world: &World, role: &str, mode: ApprovalMode) -> TestResult {
    service::save_approval_rules(
        ctx(world.pool()),
        world.admin,
        &[ApprovalRule {
            role_key: role.to_owned(),
            mode,
            threshold_percent: 85,
        }],
        now(),
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn the_worked_example_gives_four_groups_of_about_45_minutes() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let roster = students(pool, 100).await?;
    let cohort = batch(pool, &roster).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;

    let booked = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(cohort, lab, "2027-01-04T09:00:00Z", 180),
        now(),
    )
    .await?;

    assert_eq!(booked.decision, Decision::Approved);
    assert_eq!(booked.seats, 32);
    assert_eq!(booked.groups, 4);
    assert_eq!(booked.turn_minutes, 45);
    assert_eq!(booked.gpu_minutes_per_student, 40);
    let reservation = &booked.reservations[0];
    assert_eq!(reservation.state, State::Confirmed);
    let turns = service::turns(ctx(pool), world.admin, reservation.id).await?;
    let mut per_student: BTreeMap<Uuid, usize> = BTreeMap::new();
    for turn in &turns {
        if let Some(user) = turn.user_id {
            *per_student.entry(user).or_default() += 1;
        }
        assert_eq!(turn.ends_at - turn.starts_at, Duration::minutes(40));
        assert!(turn.experiment_id.is_some());
    }
    assert_eq!(per_student.len(), 100);
    assert!(per_student.values().all(|count| *count == 1));
    Ok(())
}

#[tokio::test]
async fn two_batches_overlap_when_seats_fit_and_a_third_is_refused() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let first = batch(pool, &students(pool, 50).await?).await?;
    let second = batch(pool, &students(pool, 20).await?).await?;
    let third = batch(pool, &students(pool, 40).await?).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;
    let when = "2027-01-04T09:00:00Z";

    let a = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(first, lab, when, 180),
        now(),
    )
    .await?;
    let b = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(second, lab, when, 180),
        now(),
    )
    .await?;
    let c = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(third, lab, when, 180),
        now(),
    )
    .await?;

    assert_eq!(a.decision, Decision::Approved);
    assert_eq!(b.decision, Decision::Approved);
    assert_eq!(b.seats, 7);
    assert!(
        matches!(c.decision, Decision::Alternatives { .. }),
        "{:?}",
        c.decision
    );
    assert_eq!(c.reservations[0].state, State::Requested);
    assert_eq!(live_turns(pool, c.reservations[0].id).await?, 0);
    let Decision::Alternatives { options } = c.decision else {
        return Err("expected alternatives".into());
    };
    assert!(options.iter().any(|option| matches!(
        option,
        studio_planner::contract::Alternative::OtherTime { starts_at } if *starts_at >= at("2027-01-04T12:00:00Z")
    )));
    Ok(())
}

#[tokio::test]
async fn blocked_time_refuses_labs_and_requests() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let roster = students(pool, 10).await?;
    let cohort = batch(pool, &roster).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;
    service::block(
        ctx(pool),
        world.admin,
        &BlockRequest {
            starts_at: at("2027-01-04T00:00:00Z"),
            ends_at: at("2027-01-05T00:00:00Z"),
            reason: "Holiday".to_owned(),
        },
        now(),
    )
    .await?;

    let booked = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(cohort, lab, "2027-01-04T09:00:00Z", 120),
        now(),
    )
    .await?;
    let practice = service::request(
        ctx(pool),
        Actor {
            id: roster[0],
            manager: false,
        },
        &PersonalRequest {
            kind: Kind::Practice,
            starts_at: at("2027-01-04T10:00:00Z"),
            minutes: 30,
            reason: String::new(),
        },
        now(),
    )
    .await?;
    let forced = service::decide(
        ctx(pool),
        world.admin,
        practice.id,
        &DecideRequest {
            approve: true,
            reason: String::new(),
            override_blocks: false,
        },
        now(),
    )
    .await;
    let overridden = service::decide(
        ctx(pool),
        world.admin,
        practice.id,
        &DecideRequest {
            approve: true,
            reason: "Exam preparation".to_owned(),
            override_blocks: true,
        },
        now(),
    )
    .await?;

    assert!(matches!(booked.decision, Decision::Alternatives { .. }));
    assert_eq!(live_turns(pool, booked.reservations[0].id).await?, 0);
    assert_eq!(practice.state, State::Requested);
    assert!(matches!(forced, Err(PlannerError::Conflict(_))));
    assert_eq!(overridden.state, State::Confirmed);
    assert_eq!(live_turns(pool, practice.id).await?, 1);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE plugin = 'planner' AND actor_id = $1 AND request_id LIKE '%override: Exam preparation'",
    )
    .bind(world.admin.id)
    .fetch_one(pool)
    .await?;
    assert_eq!(audited, 1);
    Ok(())
}

#[tokio::test]
async fn a_confirmed_lab_is_never_displaced() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let first = batch(pool, &students(pool, 32).await?).await?;
    let second = batch(pool, &students(pool, 32).await?).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;
    let when = "2027-01-04T09:00:00Z";
    let confirmed = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(first, lab, when, 60),
        now(),
    )
    .await?
    .reservations[0]
        .clone();

    let rival = service::book_lab(
        ctx(pool),
        world.admin,
        &request(second, lab, when, 60),
        now(),
    )
    .await?;
    let block = service::block(
        ctx(pool),
        world.admin,
        &BlockRequest {
            starts_at: at(when),
            ends_at: at("2027-01-04T10:00:00Z"),
            reason: "Maintenance".to_owned(),
        },
        now(),
    )
    .await;

    assert!(matches!(rival.decision, Decision::Alternatives { .. }));
    assert!(matches!(block, Err(PlannerError::Conflict(_))), "{block:?}");
    assert_eq!(live_turns(pool, confirmed.id).await?, 32);
    let calendar =
        service::calendar(ctx(pool), world.admin, at(when), at("2027-01-04T10:00:00Z")).await?;
    let kept = calendar
        .iter()
        .find(|reservation| reservation.id == confirmed.id)
        .ok_or("missing")?;
    assert_eq!(kept.state, State::Confirmed);
    Ok(())
}

#[tokio::test]
async fn approval_is_automatic_or_manual_per_role() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let roster = students(pool, 4).await?;
    let cohort = batch(pool, &roster).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;
    set_rule(&world, "student", ApprovalMode::Manual).await?;
    let student = Actor {
        id: roster[0],
        manager: false,
    };

    let practice = service::request(
        ctx(pool),
        student,
        &PersonalRequest {
            kind: Kind::Practice,
            starts_at: at("2027-01-06T10:00:00Z"),
            minutes: 30,
            reason: "Revision".to_owned(),
        },
        now(),
    )
    .await?;
    let automatic = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(cohort, lab, "2027-01-04T09:00:00Z", 60),
        now(),
    )
    .await?;
    set_rule(&world, "faculty", ApprovalMode::Manual).await?;
    let manual = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(cohort, lab, "2027-01-05T09:00:00Z", 60),
        now(),
    )
    .await?;
    let waiting = manual.reservations[0].id;
    let held_before_decision = live_turns(pool, waiting).await?;
    let decline_without_reason = service::decide(
        ctx(pool),
        world.admin,
        waiting,
        &DecideRequest {
            approve: false,
            reason: String::new(),
            override_blocks: false,
        },
        now(),
    )
    .await;
    let approved = service::decide(
        ctx(pool),
        world.admin,
        waiting,
        &DecideRequest {
            approve: true,
            reason: String::new(),
            override_blocks: false,
        },
        now(),
    )
    .await?;
    let declined = service::decide(
        ctx(pool),
        world.admin,
        practice.id,
        &DecideRequest {
            approve: false,
            reason: "Cluster busy".to_owned(),
            override_blocks: false,
        },
        now(),
    )
    .await?;

    assert_eq!(practice.state, State::Requested);
    assert_eq!(automatic.decision, Decision::Approved);
    assert!(matches!(manual.decision, Decision::NeedsAdmin { .. }));
    assert_eq!(held_before_decision, 0);
    assert!(matches!(
        decline_without_reason,
        Err(PlannerError::Invalid(_))
    ));
    assert_eq!(approved.state, State::Confirmed);
    assert_eq!(live_turns(pool, waiting).await?, 4);
    assert_eq!(declined.state, State::Declined);
    assert_eq!(declined.reason, "Cluster busy");
    Ok(())
}

#[tokio::test]
async fn the_threshold_admits_exactly_85_percent() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    service::save_settings(
        ctx(pool),
        world.admin,
        &PlannerSettings {
            time_margin_percent: 0,
            ..PlannerSettings::default()
        },
        now(),
    )
    .await?;
    let cohort = batch(pool, &students(pool, 32).await?).await?;
    let at_limit = lab(pool, world.mentor.id, 85, Some(4000)).await?;
    let over = lab(pool, world.mentor.id, 86, Some(4000)).await?;

    let fits = service::preview(
        ctx(pool),
        world.mentor,
        &request(cohort, at_limit, "2027-01-04T09:00:00Z", 100),
        now(),
    )
    .await?;
    let refused = service::preview(
        ctx(pool),
        world.mentor,
        &request(cohort, over, "2027-01-04T09:00:00Z", 100),
        now(),
    )
    .await?;

    assert_eq!(fits.reservations[0].gpu_minutes_needed, 2720);
    assert_eq!(fits.reservations[0].gpu_minutes_offered, 3200);
    assert_eq!(fits.decision, Decision::Approved);
    assert!(matches!(refused.decision, Decision::Alternatives { .. }));
    let Decision::Alternatives { options } = refused.decision else {
        return Err("expected alternatives".into());
    };
    assert!(options.iter().any(|option| matches!(
        option,
        studio_planner::contract::Alternative::LongerLab { minutes } if *minutes > 100
    )));
    Ok(())
}

#[tokio::test]
async fn practice_is_limited_per_student_per_week() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let student = Actor {
        id: person(pool, "student").await?,
        manager: false,
    };
    let ask = |starts_at: &str, minutes: u32| PersonalRequest {
        kind: Kind::Practice,
        starts_at: at(starts_at),
        minutes,
        reason: String::new(),
    };

    let first =
        service::request(ctx(pool), student, &ask("2027-01-05T10:00:00Z", 45), now()).await?;
    let over = service::request(ctx(pool), student, &ask("2027-01-07T10:00:00Z", 30), now()).await;
    let rest =
        service::request(ctx(pool), student, &ask("2027-01-07T10:00:00Z", 15), now()).await?;
    let next_week =
        service::request(ctx(pool), student, &ask("2027-01-12T10:00:00Z", 30), now()).await?;

    assert_eq!(first.state, State::Confirmed);
    assert!(
        matches!(over, Err(PlannerError::PracticeLimit(_))),
        "{over:?}"
    );
    assert_eq!(rest.state, State::Confirmed);
    assert_eq!(next_week.state, State::Confirmed);
    Ok(())
}

#[tokio::test]
async fn a_semester_creates_one_reservation_a_week_in_one_series() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let cohort = batch(pool, &students(pool, 8).await?).await?;
    let lab = lab(pool, world.mentor.id, 30, None).await?;
    let mut semester = request(cohort, lab, "2027-01-04T09:00:00Z", 90);
    semester.repeat_weeks = 5;

    let booked = service::book_lab(ctx(pool), world.mentor, &semester, now()).await?;

    assert_eq!(booked.reservations.len(), 5);
    let series = booked.reservations[0].series_id.ok_or("no series")?;
    assert!(
        booked
            .reservations
            .iter()
            .all(|reservation| reservation.series_id == Some(series)
                && reservation.state == State::Confirmed)
    );
    assert_eq!(
        booked.reservations[4].starts_at - booked.reservations[0].starts_at,
        Duration::weeks(4)
    );
    assert!(
        booked
            .warnings
            .iter()
            .any(|warning| warning.contains("not been measured"))
    );
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM planner_reservations WHERE series_id = $1")
            .bind(series)
            .fetch_one(pool)
            .await?;
    assert_eq!(stored, 5);
    Ok(())
}

#[tokio::test]
async fn a_student_is_never_in_two_places_at_once() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let roster = students(pool, 6).await?;
    let first = batch(pool, &roster[..4]).await?;
    let second = batch(pool, &roster[2..]).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;
    let when = "2027-01-04T09:00:00Z";

    let a = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(first, lab, when, 60),
        now(),
    )
    .await?;
    let b = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(second, lab, when, 60),
        now(),
    )
    .await?;
    let practice = service::request(
        ctx(pool),
        Actor {
            id: roster[0],
            manager: false,
        },
        &PersonalRequest {
            kind: Kind::Practice,
            starts_at: at("2027-01-04T09:10:00Z"),
            minutes: 20,
            reason: String::new(),
        },
        now(),
    )
    .await?;

    assert_eq!(a.decision, Decision::Approved);
    assert!(matches!(b.decision, Decision::Alternatives { .. }));
    assert!(
        b.warnings
            .iter()
            .any(|warning| warning.contains("already hold"))
    );
    assert_eq!(practice.state, State::Requested);
    Ok(())
}

#[tokio::test]
async fn cancelling_frees_seats_and_is_audited() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let first = batch(pool, &students(pool, 32).await?).await?;
    let second = batch(pool, &students(pool, 32).await?).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;
    let when = "2027-01-04T09:00:00Z";
    let booked = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(first, lab, when, 60),
        now(),
    )
    .await?;
    let id = booked.reservations[0].id;
    let stranger = Actor {
        id: person(pool, "faculty").await?,
        manager: false,
    };

    let later = now() + Duration::hours(1);
    let refused = service::cancel(ctx(pool), stranger, id, "Not mine", later).await;
    let cancelled = service::cancel(ctx(pool), world.mentor, id, "Mentor unwell", later).await?;
    let again = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(second, lab, when, 60),
        now(),
    )
    .await?;

    assert!(matches!(refused, Err(PlannerError::Forbidden(_))));
    assert_eq!(cancelled.reservation.state, State::Cancelled);
    assert_eq!(cancelled.emails.len(), 32);
    assert_eq!(live_turns(pool, id).await?, 0);
    let turns = service::turns(ctx(pool), world.admin, id).await?;
    assert!(turns.iter().all(|turn| turn.state == TurnState::Cancelled));
    assert_eq!(again.decision, Decision::Approved);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE plugin = 'planner' AND actor_id = $1 AND path = $2 AND request_id LIKE '%Mentor unwell'",
    )
    .bind(world.mentor.id)
    .bind(format!("/api/planner/reservations/{id}/cancel"))
    .fetch_one(pool)
    .await?;
    assert_eq!(audited, 1);
    Ok(())
}

#[tokio::test]
async fn settings_are_validated_and_stored() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let invalid = service::save_settings(
        ctx(pool),
        world.admin,
        &PlannerSettings {
            approval_threshold_percent: 0,
            ..PlannerSettings::default()
        },
        now(),
    )
    .await;
    service::save_settings(
        ctx(pool),
        world.admin,
        &PlannerSettings {
            practice_minutes_per_week: 90,
            ..PlannerSettings::default()
        },
        now(),
    )
    .await?;

    assert!(matches!(invalid, Err(PlannerError::Invalid(_))));
    assert_eq!(
        service::settings(ctx(pool))
            .await?
            .practice_minutes_per_week,
        90
    );
    Ok(())
}

fn student(id: Uuid) -> Actor {
    Actor { id, manager: false }
}

fn ask(kind: Kind, starts_at: &str, minutes: u32) -> PersonalRequest {
    PersonalRequest {
        kind,
        starts_at: at(starts_at),
        minutes,
        reason: "Generated".to_owned(),
    }
}

#[tokio::test]
async fn students_get_practice_only_inside_the_horizon_and_a_cap() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let me = student(person(pool, "student").await?);

    let personal = service::request(
        ctx(pool),
        me,
        &ask(Kind::Personal, "2027-01-04T10:00:00Z", 30),
        now(),
    )
    .await;
    let catch_up = service::request(
        ctx(pool),
        me,
        &ask(Kind::CatchUp, "2027-01-04T10:00:00Z", 30),
        now(),
    )
    .await?;
    let past = service::request(
        ctx(pool),
        me,
        &ask(Kind::Practice, "2026-12-31T10:00:00Z", 10),
        now(),
    )
    .await;
    let far = service::request(
        ctx(pool),
        me,
        &ask(Kind::Practice, "2027-01-20T10:00:00Z", 10),
        now(),
    )
    .await;
    service::request(
        ctx(pool),
        me,
        &ask(Kind::Practice, "2027-01-05T10:00:00Z", 10),
        now(),
    )
    .await?;
    service::request(
        ctx(pool),
        me,
        &ask(Kind::Practice, "2027-01-06T10:00:00Z", 10),
        now(),
    )
    .await?;
    let fourth = service::request(
        ctx(pool),
        me,
        &ask(Kind::Practice, "2027-01-07T10:00:00Z", 10),
        now(),
    )
    .await;

    assert!(
        matches!(personal, Err(PlannerError::Forbidden(_))),
        "{personal:?}"
    );
    assert_eq!(catch_up.state, State::Requested);
    assert_eq!(live_turns(pool, catch_up.id).await?, 0);
    assert!(matches!(past, Err(PlannerError::Invalid(_))), "{past:?}");
    assert!(matches!(far, Err(PlannerError::Invalid(_))), "{far:?}");
    assert!(
        matches!(fourth, Err(PlannerError::Conflict(_))),
        "{fourth:?}"
    );
    Ok(())
}

#[tokio::test]
async fn personal_use_has_a_weekly_quota() -> TestResult {
    let world = world().await?;
    let pool = world.pool();

    let first = service::request(
        ctx(pool),
        world.mentor,
        &ask(Kind::Personal, "2027-01-04T10:00:00Z", 45),
        now(),
    )
    .await?;
    let over = service::request(
        ctx(pool),
        world.mentor,
        &ask(Kind::Personal, "2027-01-05T10:00:00Z", 30),
        now(),
    )
    .await;

    assert_eq!(first.state, State::Confirmed);
    assert!(
        matches!(over, Err(PlannerError::PracticeLimit(_))),
        "{over:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_mentor_books_only_batches_they_teach_with_matching_assignments() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let cohort = batch(pool, &students(pool, 4).await?).await?;
    let other = batch(pool, &students(pool, 4).await?).await?;
    let stranger = Actor {
        id: person(pool, "faculty").await?,
        manager: false,
    };
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;
    let assignment = Uuid::new_v4();
    sqlx::query("INSERT INTO labs_assignments (id, lab_id, version, cohort_id, capacity, opens_at, due_at, published_by) VALUES ($1, $2, 1, $3, 'ready', now(), now() + interval '30 days', $4)")
        .bind(assignment)
        .bind(lab.0)
        .bind(other)
        .bind(world.mentor.id)
        .execute(pool)
        .await?;
    let mut mismatched = request(cohort, lab, "2027-01-04T09:00:00Z", 60);
    mismatched.assignment_id = Some(assignment);

    let refused = service::book_lab(
        ctx(pool),
        stranger,
        &request(cohort, lab, "2027-01-04T09:00:00Z", 60),
        now(),
    )
    .await;
    let wrong = service::book_lab(ctx(pool), world.mentor, &mismatched, now()).await;
    let admin = service::preview(
        ctx(pool),
        world.admin,
        &request(cohort, lab, "2027-01-04T09:00:00Z", 60),
        now(),
    )
    .await?;

    assert!(
        matches!(refused, Err(PlannerError::Forbidden(_))),
        "{refused:?}"
    );
    assert!(matches!(wrong, Err(PlannerError::Invalid(_))), "{wrong:?}");
    assert_eq!(admin.decision, Decision::Approved);
    Ok(())
}

#[tokio::test]
async fn others_see_busy_time_but_not_who_or_why() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let roster = students(pool, 4).await?;
    let cohort = batch(pool, &roster).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;
    let booked = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(cohort, lab, "2027-01-04T09:00:00Z", 60),
        now(),
    )
    .await?;
    let mine = student(roster[0]);
    let other = student(person(pool, "student").await?);
    let theirs = service::request(
        ctx(pool),
        other,
        &ask(Kind::Practice, "2027-01-05T10:00:00Z", 30),
        now(),
    )
    .await?;
    let stranger = Actor {
        id: person(pool, "faculty").await?,
        manager: false,
    };

    let seen = service::calendar(
        ctx(pool),
        mine,
        at("2027-01-01T00:00:00Z"),
        at("2027-01-10T00:00:00Z"),
    )
    .await?;
    let lab_id = booked.reservations[0].id;
    let my_turns = service::turns(ctx(pool), mine, lab_id).await?;
    let stranger_turns = service::turns(ctx(pool), stranger, lab_id).await?;
    let mentor_turns = service::turns(ctx(pool), world.mentor, lab_id).await?;

    let practice = seen
        .iter()
        .find(|item| item.id == theirs.id)
        .ok_or("missing")?;
    assert_eq!(practice.user_id, None);
    assert_eq!(practice.title, "Busy");
    assert_eq!(practice.reason, "");
    assert_eq!(my_turns.len(), 1);
    assert_eq!(my_turns[0].user_id, Some(roster[0]));
    assert_eq!(stranger_turns.len(), 0);
    assert_eq!(mentor_turns.len(), 4);
    Ok(())
}

#[tokio::test]
async fn a_cancelled_request_cannot_then_be_approved() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let me = student(person(pool, "student").await?);
    let waiting = service::request(
        ctx(pool),
        me,
        &ask(Kind::CatchUp, "2027-01-04T10:00:00Z", 30),
        now(),
    )
    .await?;

    service::cancel(ctx(pool), me, waiting.id, "Not needed", now()).await?;
    let approved = service::decide(
        ctx(pool),
        world.admin,
        waiting.id,
        &DecideRequest {
            approve: true,
            reason: String::new(),
            override_blocks: false,
        },
        now(),
    )
    .await;

    assert!(
        matches!(approved, Err(PlannerError::Conflict(_))),
        "{approved:?}"
    );
    assert_eq!(live_turns(pool, waiting.id).await?, 0);
    Ok(())
}

#[tokio::test]
async fn concurrent_requests_respect_the_weekly_limit_and_one_seat_per_student() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let me = student(person(pool, "student").await?);
    let first = ask(Kind::Practice, "2027-01-05T10:00:00Z", 40);
    let second = ask(Kind::Practice, "2027-01-05T10:10:00Z", 40);

    let (a, b) = tokio::join!(
        service::request(ctx(pool), me, &first, now()),
        service::request(ctx(pool), me, &second, now()),
    );

    let made = [a, b];
    assert_eq!(
        made.iter().filter(|outcome| outcome.is_ok()).count(),
        1,
        "{made:?}"
    );
    let live: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM planner_turns WHERE user_id = $1 AND state IN ('planned', 'notified', 'active')",
    )
    .bind(me.id)
    .fetch_one(pool)
    .await?;
    assert_eq!(live, 1);
    Ok(())
}

#[tokio::test]
async fn sixty_students_in_three_hours_on_thirty_two_seats_get_one_turn_each() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let roster = students(pool, 60).await?;
    let cohort = batch(pool, &roster).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;

    let booked = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(cohort, lab, "2027-01-04T09:00:00Z", 180),
        now(),
    )
    .await?;

    assert_eq!(booked.decision, Decision::Approved);
    assert_eq!(booked.seats, 32);
    assert_eq!(booked.groups, 2);
    assert_eq!(booked.turn_minutes, 90);
    let reservation = &booked.reservations[0];
    assert_eq!(reservation.state, State::Confirmed);
    let turns = service::turns(ctx(pool), world.admin, reservation.id).await?;
    let mut per_student: BTreeMap<Uuid, usize> = BTreeMap::new();
    let mut seats = std::collections::BTreeSet::new();
    for turn in &turns {
        if let Some(user) = turn.user_id {
            *per_student.entry(user).or_default() += 1;
        }
        assert!(seats.insert((turn.share_id.clone(), turn.slot, turn.starts_at)));
    }
    assert_eq!(per_student.len(), 60);
    assert!(per_student.values().all(|count| *count == 1));
    for (index, first) in turns.iter().enumerate() {
        for second in &turns[index + 1..] {
            if first.share_id == second.share_id && first.slot == second.slot {
                assert!(first.ends_at <= second.starts_at || second.ends_at <= first.starts_at);
            }
        }
    }
    Ok(())
}

async fn booked_for_next_turn(
    world: &World,
    count: usize,
) -> Result<(Vec<Uuid>, Uuid, Uuid), Box<dyn Error>> {
    let pool = world.pool();
    let roster = students(pool, count).await?;
    let cohort = batch(pool, &roster).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(4000)).await?;
    let booked = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(cohort, lab, "2027-01-04T09:00:00Z", 180),
        now(),
    )
    .await?;
    Ok((roster, booked.reservations[0].id, lab.0))
}

#[tokio::test]
async fn a_student_sees_only_their_own_next_turn() -> TestResult {
    use studio_planner::seats::store::next_turn;
    let world = world().await?;
    let pool = world.pool();
    let (roster, reservation, lab) = booked_for_next_turn(&world, 40).await?;
    let turns = service::turns(ctx(pool), world.admin, reservation).await?;

    for student in [roster[0], roster[39]] {
        let mine = turns
            .iter()
            .find(|turn| turn.user_id == Some(student))
            .ok_or("no turn")?;
        let next = next_turn(pool, &PlannerDirectory, student, now())
            .await?
            .ok_or("no next turn")?;
        assert_eq!(next.state, TurnState::Planned);
        assert_eq!(next.starts_at, mine.starts_at);
        assert_eq!(next.ends_at, mine.ends_at);
        assert_eq!(next.share_id, mine.share_id);
        assert_eq!(next.group, mine.group);
        assert_eq!(next.lab_id, Some(lab));
        assert_eq!(next.reservation_id, reservation);
        assert_eq!(next.lab_title, "Generated lab");
        assert_eq!(next.notice_minutes, 5);
        assert_eq!(next.slots, 1);
        assert!(next.gpu_id.starts_with("lab-"));
        assert_eq!(
            i64::from(next.minutes),
            (mine.ends_at - mine.starts_at).whole_minutes()
        );
    }
    let outsider = person(pool, "student").await?;
    assert_eq!(
        next_turn(pool, &PlannerDirectory, outsider, now()).await?,
        None
    );
    Ok(())
}

#[tokio::test]
async fn a_two_slot_student_sees_one_turn_with_both_slots() -> TestResult {
    use studio_planner::seats::store::next_turn;
    let world = world().await?;
    let pool = world.pool();
    let roster = students(pool, 10).await?;
    let cohort = batch(pool, &roster).await?;
    let lab = lab(pool, world.mentor.id, 30, Some(8000)).await?;
    service::book_lab(
        ctx(pool),
        world.mentor,
        &request(cohort, lab, "2027-01-04T09:00:00Z", 180),
        now(),
    )
    .await?;
    let student = roster[0];
    let rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM planner_turns t WHERE t.user_id = $1 \
         AND t.starts_at = (SELECT MIN(starts_at) FROM planner_turns WHERE user_id = $1)",
    )
    .bind(student)
    .fetch_one(pool)
    .await?;
    assert_eq!(rows, 2);
    let next = next_turn(pool, &PlannerDirectory, student, now())
        .await?
        .ok_or("no next turn")?;
    assert_eq!(next.slots, 2);
    assert_eq!(next.gpu_gb, 12);
    Ok(())
}

#[tokio::test]
async fn the_active_turn_shows_and_finished_or_cancelled_turns_do_not() -> TestResult {
    use studio_planner::seats::store::next_turn;
    let world = world().await?;
    let pool = world.pool();
    let (roster, reservation, _) = booked_for_next_turn(&world, 40).await?;
    let student = roster[0];
    let turns = service::turns(ctx(pool), world.admin, reservation).await?;
    let mine = turns
        .iter()
        .find(|turn| turn.user_id == Some(student))
        .ok_or("no turn")?;
    let during = mine.starts_at + Duration::minutes(1);

    sqlx::query("UPDATE planner_turns SET state = 'active' WHERE user_id = $1")
        .bind(student)
        .execute(pool)
        .await?;
    let active = next_turn(pool, &PlannerDirectory, student, during)
        .await?
        .ok_or("no active turn")?;
    assert_eq!(active.state, TurnState::Active);

    sqlx::query("UPDATE planner_turns SET state = 'missed' WHERE user_id = $1")
        .bind(student)
        .execute(pool)
        .await?;
    let missed = next_turn(pool, &PlannerDirectory, student, during)
        .await?
        .ok_or("no missed turn")?;
    assert_eq!(missed.state, TurnState::Missed);
    assert_eq!(
        next_turn(pool, &PlannerDirectory, student, mine.ends_at).await?,
        None
    );

    sqlx::query("UPDATE planner_turns SET state = 'finished' WHERE user_id = $1")
        .bind(student)
        .execute(pool)
        .await?;
    assert_eq!(
        next_turn(pool, &PlannerDirectory, student, now()).await?,
        None
    );

    Ok(())
}

#[tokio::test]
async fn a_cancelled_lab_leaves_no_next_turn() -> TestResult {
    use studio_planner::seats::store::next_turn;
    let world = world().await?;
    let pool = world.pool();
    let (roster, reservation, _) = booked_for_next_turn(&world, 40).await?;
    let other = roster[1];
    assert!(
        next_turn(pool, &PlannerDirectory, other, now())
            .await?
            .is_some()
    );
    service::cancel(
        ctx(pool),
        world.mentor,
        reservation,
        "Mentor unwell",
        now() + Duration::hours(1),
    )
    .await?;
    assert_eq!(
        next_turn(pool, &PlannerDirectory, other, now()).await?,
        None
    );
    Ok(())
}

#[tokio::test]
async fn a_gpu_lab_waits_for_an_administrator_while_no_gpu_is_set_up() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    sqlx::query("UPDATE planner_gpus SET in_service = false")
        .execute(pool)
        .await?;
    let empty = batch(pool, &[]).await?;
    let full = batch(pool, &students(pool, 2).await?).await?;
    let gpu_lab = lab(pool, world.admin.id, 20, Some(4_000)).await?;

    for (cohort, time) in [
        (empty, "2027-01-05T04:00:00Z"),
        (full, "2027-01-06T04:00:00Z"),
    ] {
        let booked = service::book_lab(
            ctx(pool),
            world.admin,
            &request(cohort, gpu_lab, time, 120),
            now(),
        )
        .await?;
        assert!(
            matches!(&booked.decision, Decision::NeedsAdmin { reason } if reason.contains("no GPU is set up")),
            "{:?}",
            booked.decision
        );
        assert_eq!(booked.reservations[0].state, State::Requested);
        let approved = service::decide(
            ctx(pool),
            world.admin,
            booked.reservations[0].id,
            &DecideRequest {
                approve: true,
                reason: String::new(),
                override_blocks: false,
            },
            now(),
        )
        .await;
        assert!(matches!(approved, Err(PlannerError::Conflict(_))));
    }
    Ok(())
}

#[tokio::test]
async fn a_lab_cannot_be_booked_for_a_time_that_has_passed() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let class = batch(pool, &students(pool, 2).await?).await?;
    let cpu_lab = lab(pool, world.admin.id, 20, None).await?;
    let wanted = request(class, cpu_lab, "2027-01-05T04:00:00Z", 120);

    let late = wanted.starts_at + time::Duration::minutes(6);
    let previewed = service::preview(ctx(pool), world.admin, &wanted, late).await;
    let booked = service::book_lab(ctx(pool), world.admin, &wanted, late).await;
    let just_started = service::book_lab(
        ctx(pool),
        world.admin,
        &wanted,
        wanted.starts_at + time::Duration::minutes(2),
    )
    .await;

    assert!(matches!(previewed, Err(PlannerError::Invalid(_))));
    assert!(
        matches!(&booked, Err(PlannerError::Invalid(why)) if why.contains("already passed")),
        "{booked:?}"
    );
    assert!(just_started.is_ok(), "{just_started:?}");
    Ok(())
}
