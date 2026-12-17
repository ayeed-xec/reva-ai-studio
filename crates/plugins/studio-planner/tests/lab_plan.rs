use std::error::Error;

use sqlx::PgPool;
use studio_db::TestDb;
use studio_planner::contract::{
    ApprovalMode, ApprovalRule, DecideRequest, Decision, LabRequest, PlanOverrides, State,
};
use studio_planner::error::PlannerError;
use studio_planner::lab_plan;
use studio_planner::service::{self, Actor, Ctx};
use studio_plugin::ManualClock;
use studio_server::planner::PlannerDirectory;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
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
        plan: PlanOverrides::default(),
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

async fn booked(
    world: &World,
    count: usize,
    gpu_minutes: i32,
    memory_mb: i32,
    starts_at: &str,
) -> Result<(Uuid, Vec<Uuid>), Box<dyn Error>> {
    let pool = world.pool();
    let roster = students(pool, count).await?;
    let cohort = batch(pool, &roster).await?;
    let lab = lab(pool, world.mentor.id, gpu_minutes, Some(memory_mb)).await?;
    let preview = service::book_lab(
        ctx(pool),
        world.mentor,
        &request(cohort, lab, starts_at, 120),
        now(),
    )
    .await?;
    let reservation = preview.reservations[0].id;
    Ok((reservation, roster))
}

fn groups(count: u32) -> PlanOverrides {
    PlanOverrides {
        groups: Some(count),
        ..PlanOverrides::default()
    }
}

async fn seat_times(
    pool: &PgPool,
    reservation: Uuid,
) -> Result<Vec<(String, i16, OffsetDateTime, OffsetDateTime)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT share_id, slot, starts_at, ends_at FROM planner_turns WHERE reservation_id = $1 ORDER BY share_id, slot, starts_at",
    )
    .bind(reservation)
    .fetch_all(pool)
    .await
}

async fn audited(pool: &PgPool, like: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE plugin = 'planner' AND request_id LIKE $1",
    )
    .bind(like)
    .fetch_one(pool)
    .await
}

#[tokio::test]
async fn an_admin_splits_a_two_hour_lab_into_four_groups_and_students_hear_of_new_times()
-> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let (reservation, _) = booked(&world, 60, 20, 4000, "2027-01-04T09:00:00Z").await?;

    let before = lab_plan::lab_plan(ctx(pool), world.admin, reservation, now()).await?;
    assert_eq!(
        (before.groups, before.turn_minutes, before.working_minutes),
        (2, 60, 55)
    );
    assert_eq!(before.automatic.groups, 2);

    let preview =
        lab_plan::preview_plan(ctx(pool), world.admin, reservation, &groups(4), now()).await?;
    assert_eq!(
        (
            preview.groups,
            preview.turn_minutes,
            preview.working_minutes
        ),
        (4, 30, 25)
    );
    assert_eq!(preview.decision, Decision::Approved);
    assert_eq!(seat_times(pool, reservation).await?.len(), 60);

    let saved = lab_plan::save_plan(
        ctx(pool),
        world.admin,
        reservation,
        &groups(4),
        &ManualClock::starting_at(now()),
    )
    .await?;
    assert_eq!(saved.view.rows.len(), 4);
    assert!(saved.moved.len() > 1, "{:?}", saved.moved);
    assert!(
        saved
            .moved
            .iter()
            .all(|moved| moved.ends_at > moved.starts_at)
    );
    let seats = seat_times(pool, reservation).await?;
    assert_eq!(seats.len(), 60);
    for (index, first) in seats.iter().enumerate() {
        for second in &seats[index + 1..] {
            if first.0 == second.0 && first.1 == second.1 {
                assert!(first.3 <= second.2 || second.3 <= first.2);
            }
        }
    }
    let shown = lab_plan::lab_plan(ctx(pool), world.admin, reservation, now()).await?;
    assert_eq!(shown.overrides.groups, Some(4));
    assert_eq!(shown.rows.len(), 4);
    assert_eq!(shown.rows[0].working_minutes, 25);
    assert_eq!(
        audited(pool, "planner lab plan changed%groups 4%").await?,
        1
    );

    let turn = lab_plan::preview_plan(
        ctx(pool),
        world.admin,
        reservation,
        &PlanOverrides {
            turn_minutes: Some(40),
            ..PlanOverrides::default()
        },
        now(),
    )
    .await?;
    assert_eq!((turn.groups, turn.turn_minutes), (3, 40));
    Ok(())
}

#[tokio::test]
async fn invalid_splits_and_plans_that_do_not_fit_are_refused_and_keep_turns() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let (reservation, _) = booked(&world, 60, 40, 4000, "2027-01-04T09:00:00Z").await?;
    let kept = seat_times(pool, reservation).await?;

    let one = lab_plan::save_plan(
        ctx(pool),
        world.admin,
        reservation,
        &groups(1),
        &ManualClock::starting_at(now()),
    )
    .await;
    assert!(matches!(one, Err(PlannerError::Invalid(_))));
    let short = lab_plan::save_plan(
        ctx(pool),
        world.admin,
        reservation,
        &PlanOverrides {
            groups: Some(3),
            turn_minutes: Some(50),
            ..PlanOverrides::default()
        },
        &ManualClock::starting_at(now()),
    )
    .await;
    assert!(matches!(short, Err(PlannerError::Invalid(_))));
    let crowded = lab_plan::save_plan(
        ctx(pool),
        world.admin,
        reservation,
        &groups(4),
        &ManualClock::starting_at(now()),
    )
    .await;
    assert!(matches!(crowded, Err(PlannerError::Conflict(text)) if text.contains("does not fit")));
    let preview =
        lab_plan::preview_plan(ctx(pool), world.admin, reservation, &groups(4), now()).await?;
    assert!(matches!(preview.decision, Decision::Alternatives { .. }));
    assert_eq!(seat_times(pool, reservation).await?, kept);
    Ok(())
}

#[tokio::test]
async fn replanning_leaves_other_labs_alone_and_a_started_lab_is_refused() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let (first, _) = booked(&world, 16, 20, 4000, "2027-01-04T09:00:00Z").await?;
    let (second, _) = booked(&world, 16, 20, 4000, "2027-01-04T09:00:00Z").await?;
    let other = seat_times(pool, second).await?;

    lab_plan::save_plan(
        ctx(pool),
        world.admin,
        first,
        &groups(2),
        &ManualClock::starting_at(now()),
    )
    .await?;
    assert_eq!(seat_times(pool, second).await?, other);
    assert_eq!(live_turns(pool, first).await?, 16);

    let started = at("2027-01-04T09:01:00Z");
    let late = lab_plan::save_plan(
        ctx(pool),
        world.admin,
        first,
        &groups(1),
        &ManualClock::starting_at(started),
    )
    .await;
    assert!(matches!(late, Err(PlannerError::Conflict(text)) if text.contains("started")));
    Ok(())
}

#[tokio::test]
async fn packing_past_measured_memory_needs_an_admin_and_a_reason_and_is_audited() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let (reservation, _) = booked(&world, 8, 20, 20000, "2027-01-04T09:00:00Z").await?;
    let packed = PlanOverrides {
        students_per_share: Some(2),
        ..PlanOverrides::default()
    };

    let mentor = lab_plan::save_plan(
        ctx(pool),
        world.mentor,
        reservation,
        &packed,
        &ManualClock::starting_at(now()),
    )
    .await;
    assert!(matches!(mentor, Err(PlannerError::Forbidden(_))));
    let silent = lab_plan::save_plan(
        ctx(pool),
        world.admin,
        reservation,
        &packed,
        &ManualClock::starting_at(now()),
    )
    .await;
    assert!(matches!(silent, Err(PlannerError::Invalid(_))));

    let reasoned = PlanOverrides {
        reason: "Exam week, smaller batch size tested".to_owned(),
        ..packed
    };
    let saved = lab_plan::save_plan(
        ctx(pool),
        world.admin,
        reservation,
        &reasoned,
        &ManualClock::starting_at(now()),
    )
    .await?;
    assert!(saved.view.memory_warning.is_some());
    assert!(saved.view.needs_reason);
    assert_eq!(saved.view.students_per_share, 2);
    let over: bool =
        sqlx::query_scalar("SELECT over_memory FROM planner_lab_plans WHERE reservation_id = $1")
            .bind(reservation)
            .fetch_one(pool)
            .await?;
    assert!(over);
    assert_eq!(
        audited(
            pool,
            "%over measured memory%Exam week, smaller batch size tested"
        )
        .await?,
        1
    );

    let mentor_fine = lab_plan::save_plan(
        ctx(pool),
        world.mentor,
        reservation,
        &groups(2),
        &ManualClock::starting_at(now()),
    )
    .await?;
    assert_eq!(mentor_fine.view.groups, 2);
    Ok(())
}

#[tokio::test]
async fn mentors_shape_a_booking_within_the_automatic_limits() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let roster = students(pool, 60).await?;
    let cohort = batch(pool, &roster).await?;
    let lab = lab(pool, world.mentor.id, 20, Some(20000)).await?;
    let mut shaped = request(cohort, lab, "2027-01-04T09:00:00Z", 120);
    shaped.plan = groups(8);
    let preview = service::preview(ctx(pool), world.mentor, &shaped, now()).await?;
    assert_eq!(preview.groups, 8);
    assert_eq!(preview.rows.len(), 8);

    shaped.plan = PlanOverrides {
        students_per_share: Some(4),
        reason: "More students".to_owned(),
        ..PlanOverrides::default()
    };
    let packed = service::preview(ctx(pool), world.mentor, &shaped, now()).await;
    assert!(matches!(packed, Err(PlannerError::Forbidden(_))));

    let (reservation, _) = booked(&world, 4, 20, 4000, "2027-01-05T09:00:00Z").await?;
    let outsider = Actor {
        id: person(pool, "faculty").await?,
        manager: false,
    };
    let foreign = lab_plan::save_plan(
        ctx(pool),
        outsider,
        reservation,
        &groups(2),
        &ManualClock::starting_at(now()),
    )
    .await;
    assert!(matches!(foreign, Err(PlannerError::Forbidden(_))));
    Ok(())
}

#[tokio::test]
async fn a_requested_lab_keeps_its_plan_until_approval() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    set_rule(&world, "faculty", ApprovalMode::Manual).await?;
    let (reservation, _) = booked(&world, 60, 20, 4000, "2027-01-04T09:00:00Z").await?;
    assert_eq!(live_turns(pool, reservation).await?, 0);

    lab_plan::save_plan(
        ctx(pool),
        world.admin,
        reservation,
        &groups(4),
        &ManualClock::starting_at(now()),
    )
    .await?;
    let approved = service::decide(
        ctx(pool),
        world.admin,
        reservation,
        &DecideRequest {
            approve: true,
            reason: String::new(),
            override_blocks: false,
        },
        now(),
    )
    .await?;
    assert_eq!(approved.state, State::Confirmed);
    let shown = lab_plan::lab_plan(ctx(pool), world.admin, reservation, now()).await?;
    assert_eq!(shown.rows.len(), 4);
    assert_eq!(shown.rows[1].starts_at, at("2027-01-04T09:30:00Z"));
    Ok(())
}

#[tokio::test]
async fn concurrent_replans_of_neighbouring_labs_never_double_book() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let (first, _) = booked(&world, 16, 20, 4000, "2027-01-04T09:00:00Z").await?;
    let (second, _) = booked(&world, 16, 20, 4000, "2027-01-04T09:00:00Z").await?;
    let clock = ManualClock::starting_at(now());
    let (three, two) = (groups(3), groups(2));
    let (one, two) = tokio::join!(
        lab_plan::save_plan(ctx(pool), world.admin, first, &three, &clock),
        lab_plan::save_plan(ctx(pool), world.admin, second, &two, &clock),
    );
    one?;
    two?;
    let clashes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM planner_turns a JOIN planner_turns b
           ON a.id < b.id AND a.share_id = b.share_id AND a.slot = b.slot
          AND tstzrange(a.starts_at, a.ends_at) && tstzrange(b.starts_at, b.ends_at)
         WHERE a.state IN ('planned', 'notified', 'active') AND b.state IN ('planned', 'notified', 'active')",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(clashes, 0);
    assert_eq!(
        live_turns(pool, first).await? + live_turns(pool, second).await?,
        32
    );
    Ok(())
}

#[tokio::test]
async fn a_lab_whose_students_are_being_called_is_not_replanned() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    for state in ["notified", "active"] {
        let (reservation, _) = booked(&world, 16, 20, 4000, "2027-01-04T09:00:00Z").await?;
        let turn: Uuid = sqlx::query_scalar(
            "UPDATE planner_turns SET state = $2::planner_turn_state
             WHERE id = (SELECT id FROM planner_turns WHERE reservation_id = $1 ORDER BY starts_at, share_id, slot LIMIT 1)
             RETURNING id",
        )
        .bind(reservation)
        .bind(state)
        .fetch_one(pool)
        .await?;
        sqlx::query(
            "INSERT INTO planner_seat_events (id, turn_id, kind) VALUES ($1, $2, 'joined')",
        )
        .bind(Uuid::new_v4())
        .bind(turn)
        .execute(pool)
        .await?;
        let kept = seat_times(pool, reservation).await?;

        let refused = lab_plan::save_plan(
            ctx(pool),
            world.admin,
            reservation,
            &groups(2),
            &ManualClock::starting_at(now()),
        )
        .await;

        assert!(
            matches!(refused, Err(PlannerError::Conflict(text)) if text.contains("live class")),
            "{state}"
        );
        assert_eq!(seat_times(pool, reservation).await?, kept);
        let events: i64 =
            sqlx::query_scalar("SELECT count(*) FROM planner_seat_events WHERE turn_id = $1")
                .bind(turn)
                .fetch_one(pool)
                .await?;
        assert_eq!(events, 1);
    }
    Ok(())
}

#[tokio::test]
async fn the_started_check_reads_the_clock_after_the_calendar_lock() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let (reservation, _) = booked(&world, 16, 20, 4000, "2027-01-04T09:00:00Z").await?;
    let kept = seat_times(pool, reservation).await?;
    let clock = ManualClock::starting_at(at("2027-01-04T08:59:00Z"));
    let mut holder = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('planner_calendar'))")
        .execute(&mut *holder)
        .await?;
    let plan = groups(2);
    let (saved, released) = tokio::join!(
        lab_plan::save_plan(ctx(pool), world.admin, reservation, &plan, &clock),
        async {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            clock.advance(time::Duration::minutes(2));
            holder.commit().await
        },
    );
    released?;
    assert!(matches!(saved, Err(PlannerError::Conflict(text)) if text.contains("started")));
    assert_eq!(seat_times(pool, reservation).await?, kept);
    Ok(())
}

#[tokio::test]
async fn students_who_join_or_leave_the_batch_hear_they_gained_or_lost_a_turn() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let (reservation, roster) = booked(&world, 8, 20, 4000, "2027-01-04T09:00:00Z").await?;
    let cohort: Uuid =
        sqlx::query_scalar("SELECT cohort_id FROM planner_reservations WHERE id = $1")
            .bind(reservation)
            .fetch_one(pool)
            .await?;
    let leaver = roster[0];
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(leaver)
        .execute(pool)
        .await?;
    let joiner = person(pool, "student").await?;
    sqlx::query(
        "INSERT INTO people_enrolments (id, cohort_id, roll_number, display_name, email)
         SELECT $1, $2, 'R9999', 'Generated student', email FROM users WHERE id = $3",
    )
    .bind(Uuid::new_v4())
    .bind(cohort)
    .bind(joiner)
    .execute(pool)
    .await?;

    let saved = lab_plan::save_plan(
        ctx(pool),
        world.admin,
        reservation,
        &groups(2),
        &ManualClock::starting_at(now()),
    )
    .await?;

    let change_of = |user: Uuid| {
        saved
            .moved
            .iter()
            .find(|moved| moved.user == user)
            .map(|moved| moved.change.clone())
    };
    assert_eq!(change_of(leaver), Some(lab_plan::Change::Removed));
    assert_eq!(change_of(joiner), Some(lab_plan::Change::Added));
    assert_eq!(saved.reservation.id, reservation);
    Ok(())
}

#[tokio::test]
async fn an_admin_replan_is_judged_by_the_lab_owners_approval_rule() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let (reservation, _) = booked(&world, 60, 20, 4000, "2027-01-04T09:00:00Z").await?;
    service::save_approval_rules(
        ctx(pool),
        world.admin,
        &[ApprovalRule {
            role_key: "faculty".to_owned(),
            mode: ApprovalMode::Automatic,
            threshold_percent: 30,
        }],
        now(),
    )
    .await?;

    let preview =
        lab_plan::preview_plan(ctx(pool), world.admin, reservation, &groups(2), now()).await?;

    assert!(matches!(preview.decision, Decision::Alternatives { .. }));
    Ok(())
}

#[tokio::test]
async fn a_cancelled_lab_is_refused_as_cancelled_even_with_called_students() -> TestResult {
    let world = world().await?;
    let pool = world.pool();
    let (reservation, _) = booked(&world, 8, 20, 4000, "2027-01-04T09:00:00Z").await?;
    sqlx::query("UPDATE planner_turns SET state = 'notified' WHERE reservation_id = $1")
        .bind(reservation)
        .execute(pool)
        .await?;
    sqlx::query("UPDATE planner_reservations SET state = 'cancelled', decided_by = $2, reason = 'Generated cancellation', decided_at = now() WHERE id = $1")
        .bind(reservation)
        .bind(world.admin.id)
        .execute(pool)
        .await?;

    let refused = lab_plan::save_plan(
        ctx(pool),
        world.admin,
        reservation,
        &groups(2),
        &ManualClock::starting_at(now()),
    )
    .await;

    assert!(
        matches!(&refused, Err(PlannerError::Conflict(text)) if text.contains("cancelled")),
        "{refused:?}"
    );
    Ok(())
}
