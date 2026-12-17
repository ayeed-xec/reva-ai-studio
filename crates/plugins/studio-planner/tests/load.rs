use std::error::Error;

use sqlx::PgPool;
use studio_db::TestDb;
use studio_planner::contract::{
    ApprovalMode, ApprovalRule, DecideRequest, Decision, Kind, LabRequest, PersonalRequest,
    Reservation, State,
};
use studio_planner::error::PlannerError;
use studio_planner::service::{self, Actor, Ctx};
use studio_server::planner::PlannerDirectory;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

const STUDENTS: usize = 80;

fn at(text: &str) -> OffsetDateTime {
    OffsetDateTime::parse(text, &Rfc3339).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn now() -> OffsetDateTime {
    at("2027-01-01T08:00:00Z")
}

fn ctx(pool: &PgPool) -> Ctx<'_> {
    Ctx {
        pool,
        directory: &PlannerDirectory,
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

async fn seats(pool: &PgPool) -> Result<(), sqlx::Error> {
    for (gpu, index) in [("lab-a", 0), ("lab-b", 1)] {
        sqlx::query("INSERT INTO planner_gpus (id, node, gpu_index, memory_gb, role) VALUES ($1, 'node-1', $2, 96, 'student_lab')")
            .bind(gpu)
            .bind(index)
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
    Ok(())
}

async fn batch(pool: &PgPool, mentor: Uuid, students: &[Uuid]) -> Result<Uuid, sqlx::Error> {
    let cohort = Uuid::new_v4();
    sqlx::query("INSERT INTO people_cohorts (id, name, year_of_study) VALUES ($1, $2, 1)")
        .bind(cohort)
        .bind(format!("Batch {}", cohort.simple()))
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source)
         SELECT gen_random_uuid(), $2, roles.id, 'batch', $1, 'admin' FROM roles WHERE roles.key = 'batch_teacher'",
    )
    .bind(cohort)
    .bind(mentor)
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

async fn lab(pool: &PgPool, author: Uuid) -> Result<(Uuid, i32), sqlx::Error> {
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
    sqlx::query("INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, device, minutes, measured_seconds, measured_memory_mb, measured_at) VALUES ($1, $2, 1, 0, 'Train', 'gpu', 30, 60, 4000, $3)")
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(now())
        .execute(pool)
        .await?;
    sqlx::query("UPDATE labs_versions SET published_at = now() WHERE lab_id = $1 AND number = 1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok((id, 1))
}

async fn double_booked(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM planner_turns a JOIN planner_turns b
           ON a.id < b.id AND a.state IN ('planned', 'notified', 'active') AND b.state IN ('planned', 'notified', 'active')
          AND tstzrange(a.starts_at, a.ends_at) && tstzrange(b.starts_at, b.ends_at)
          AND ((a.share_id = b.share_id AND a.slot = b.slot) OR a.user_id = b.user_id)",
    )
    .fetch_one(pool)
    .await
}

async fn over_quota(pool: &PgPool, limit: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM (
           SELECT user_id FROM planner_reservations
           WHERE kind = 'practice' AND state IN ('requested', 'confirmed', 'finished')
           GROUP BY user_id, date_trunc('week', starts_at)
           HAVING sum(extract(epoch FROM ends_at - starts_at) / 60) > $1) over",
    )
    .bind(limit)
    .fetch_one(pool)
    .await
}

async fn confirmed_seats(pool: &PgPool, reservation: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM planner_turns WHERE reservation_id = $1 AND state IN ('planned', 'notified', 'active')",
    )
    .bind(reservation)
    .fetch_one(pool)
    .await
}

fn practice(starts_at: &str, minutes: u32) -> PersonalRequest {
    PersonalRequest {
        kind: Kind::Practice,
        starts_at: at(starts_at),
        minutes,
        reason: String::new(),
    }
}

fn well_formed(outcome: &Result<Reservation, PlannerError>) -> bool {
    match outcome {
        Ok(_) => true,
        Err(error) => {
            matches!(
                error,
                PlannerError::Conflict(_) | PlannerError::PracticeLimit(_) | PlannerError::Busy(_)
            ) && !error.to_string().is_empty()
        }
    }
}

async fn ask_all(
    pool: &PgPool,
    asks: Vec<(Uuid, PersonalRequest)>,
) -> Result<Vec<Result<Reservation, PlannerError>>, Box<dyn Error>> {
    let mut tasks = Vec::with_capacity(asks.len());
    for (student, ask) in asks {
        let pool = pool.clone();
        tasks.push(tokio::spawn(async move {
            let actor = Actor {
                id: student,
                manager: false,
            };
            service::request(ctx(&pool), actor, &ask, now()).await
        }));
    }
    let mut outcomes = Vec::with_capacity(tasks.len());
    for task in tasks {
        outcomes.push(task.await?);
    }
    Ok(outcomes)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn eighty_students_asking_for_the_same_hour_get_answers_not_errors() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    seats(pool).await?;
    let mut asks = Vec::with_capacity(STUDENTS);
    for _ in 0..STUDENTS {
        asks.push((
            person(pool, "student").await?,
            practice("2027-01-05T10:00:00Z", 60),
        ));
    }

    let started = std::time::Instant::now();
    let outcomes = ask_all(pool, asks).await?;
    let elapsed = started.elapsed();

    let broken: Vec<String> = outcomes
        .iter()
        .filter(|outcome| !well_formed(outcome))
        .map(|outcome| format!("{outcome:?}"))
        .collect();
    assert_eq!(broken, Vec::<String>::new());
    let confirmed = outcomes
        .iter()
        .filter(
            |outcome| matches!(outcome, Ok(reservation) if reservation.state == State::Confirmed),
        )
        .count();
    let busy = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Err(PlannerError::Busy(_))))
        .count();
    assert!(confirmed <= 32, "{confirmed} confirmed on 32 seats");
    if busy == 0 {
        assert_eq!(confirmed, 32);
    }
    assert_eq!(double_booked(pool).await?, 0);
    assert_eq!(over_quota(pool, 60).await?, 0);
    assert!(elapsed.as_secs() < 60, "took {elapsed:?}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn one_student_racing_herself_stays_inside_the_weekly_limit() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    seats(pool).await?;
    let mut asks = Vec::new();
    for _ in 0..20 {
        let student = person(pool, "student").await?;
        asks.push((student, practice("2027-01-05T10:00:00Z", 40)));
        asks.push((student, practice("2027-01-06T10:00:00Z", 40)));
    }

    let outcomes = ask_all(pool, asks).await?;

    assert!(outcomes.iter().all(well_formed), "{outcomes:?}");
    let limited = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Err(PlannerError::PracticeLimit(_))))
        .count();
    let busy = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Err(PlannerError::Busy(_))))
        .count();
    assert!(
        limited <= 20 && limited + busy >= 20,
        "{limited} limited, {busy} busy"
    );
    assert_eq!(over_quota(pool, 60).await?, 0);
    assert_eq!(double_booked(pool).await?, 0);
    Ok(())
}

fn lab_request(cohort: Uuid, lab: (Uuid, i32)) -> LabRequest {
    LabRequest {
        cohort_id: cohort,
        assignment_id: None,
        lab_id: lab.0,
        lab_version: lab.1,
        starts_at: at("2027-01-04T09:00:00Z"),
        minutes: 60,
        repeat_weeks: 0,
        plan: studio_planner::contract::PlanOverrides::default(),
    }
}

struct LabWorld {
    database: TestDb,
    mentor: Actor,
    roster: Vec<Uuid>,
    cohort: Uuid,
    lab: (Uuid, i32),
}

async fn lab_world() -> Result<LabWorld, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    seats(pool).await?;
    let mentor = Actor {
        id: person(pool, "faculty").await?,
        manager: false,
    };
    let mut roster = Vec::new();
    for _ in 0..8 {
        roster.push(person(pool, "student").await?);
    }
    let cohort = batch(pool, mentor.id, &roster).await?;
    let lab = lab(pool, mentor.id).await?;
    Ok(LabWorld {
        database,
        mentor,
        roster,
        cohort,
        lab,
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn a_confirmed_lab_keeps_its_seats_while_practice_requests_race() -> TestResult {
    let world = lab_world().await?;
    let pool = world.database.db().pool();
    let booked = service::book_lab(
        ctx(pool),
        world.mentor,
        &lab_request(world.cohort, world.lab),
        now(),
    )
    .await?;
    assert_eq!(booked.decision, Decision::Approved);
    let reservation = booked
        .reservations
        .first()
        .map(|reservation| reservation.id)
        .unwrap_or_default();
    let before = confirmed_seats(pool, reservation).await?;
    assert!(before >= 8, "{before} seats");
    let mut asks = Vec::new();
    for student in &world.roster {
        asks.push((*student, practice("2027-01-04T09:00:00Z", 30)));
    }
    for _ in 0..40 {
        asks.push((
            person(pool, "student").await?,
            practice("2027-01-04T09:00:00Z", 30),
        ));
    }

    let outcomes = ask_all(pool, asks).await?;

    assert!(outcomes.iter().all(well_formed), "{outcomes:?}");
    for outcome in &outcomes[..world.roster.len()] {
        assert!(
            !matches!(outcome, Ok(reservation) if reservation.state == State::Confirmed),
            "{outcome:?}"
        );
    }
    assert_eq!(confirmed_seats(pool, reservation).await?, before);
    assert_eq!(double_booked(pool).await?, 0);
    assert_eq!(over_quota(pool, 60).await?, 0);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_block_committed_while_a_request_waits_is_honoured() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    seats(pool).await?;
    let admin = person(pool, "admin").await?;
    let student = person(pool, "student").await?;
    let mut holder = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('planner_calendar'))")
        .execute(&mut *holder)
        .await?;
    let waiting = {
        let pool = pool.clone();
        tokio::spawn(async move {
            let actor = Actor {
                id: student,
                manager: false,
            };
            service::request(
                ctx(&pool),
                actor,
                &practice("2027-01-05T10:00:00Z", 30),
                now(),
            )
            .await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, title, starts_at, ends_at, students, gpu_minutes_needed, gpu_minutes_offered, slots_per_student, requested_by, reason)
         VALUES ($1, 'block', 'confirmed', 'Maintenance', $2, $3, 0, 0, 0, 1, $4, 'Maintenance')",
    )
    .bind(Uuid::new_v4())
    .bind(at("2027-01-05T09:00:00Z"))
    .bind(at("2027-01-05T12:00:00Z"))
    .bind(admin)
    .execute(&mut *holder)
    .await?;
    holder.commit().await?;

    let outcomes = vec![waiting.await?];

    assert!(outcomes.iter().all(well_formed), "{outcomes:?}");
    assert!(
        !outcomes.iter().any(
            |outcome| matches!(outcome, Ok(reservation) if reservation.state == State::Confirmed)
        ),
        "{outcomes:?}"
    );
    let turns: i64 = sqlx::query_scalar("SELECT count(*) FROM planner_turns")
        .fetch_one(pool)
        .await?;
    assert_eq!(turns, 0);
    Ok(())
}

#[tokio::test]
async fn deciding_a_cancelled_request_is_a_conflict() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    seats(pool).await?;
    let admin = Actor {
        id: person(pool, "admin").await?,
        manager: true,
    };
    let student = Actor {
        id: person(pool, "student").await?,
        manager: false,
    };
    service::save_approval_rules(
        ctx(pool),
        admin,
        &[ApprovalRule {
            role_key: "student".to_owned(),
            mode: ApprovalMode::Manual,
            threshold_percent: 85,
        }],
        now(),
    )
    .await?;
    let asked = service::request(
        ctx(pool),
        student,
        &practice("2027-01-05T10:00:00Z", 30),
        now(),
    )
    .await?;
    assert_eq!(asked.state, State::Requested);
    service::cancel(ctx(pool), student, asked.id, "Changed my mind", now()).await?;

    let decided = service::decide(
        ctx(pool),
        admin,
        asked.id,
        &DecideRequest {
            approve: true,
            override_blocks: false,
            reason: String::new(),
        },
        now(),
    )
    .await;

    assert!(
        matches!(decided, Err(PlannerError::Conflict(_))),
        "{decided:?}"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_replans_on_a_small_pool_never_starve_the_lock_holder() -> TestResult {
    let world = lab_world().await?;
    let pool = world.database.db().pool();
    let mut labs = Vec::new();
    for day in ["04", "05", "06", "07"] {
        let request = LabRequest {
            starts_at: at(&format!("2027-01-{day}T09:00:00Z")),
            ..lab_request(world.cohort, world.lab)
        };
        let booked = service::book_lab(ctx(pool), world.mentor, &request, now()).await?;
        labs.push(
            booked
                .reservations
                .first()
                .map(|reservation| reservation.id)
                .unwrap_or_default(),
        );
    }
    let small = sqlx::postgres::PgPoolOptions::new()
        .max_connections(3)
        .acquire_timeout(std::time::Duration::from_secs(3))
        .connect_with((*pool.connect_options()).clone())
        .await?;
    let mut tasks = Vec::new();
    for round in 0..16u32 {
        let small = small.clone();
        let reservation = labs[usize::try_from(round).unwrap_or(0) % labs.len()];
        let mentor = world.mentor;
        tasks.push(tokio::spawn(async move {
            let overrides = studio_planner::contract::PlanOverrides {
                groups: Some(1),
                ..studio_planner::contract::PlanOverrides::default()
            };
            studio_planner::lab_plan::save_plan(
                ctx(&small),
                mentor,
                reservation,
                &overrides,
                &studio_plugin::ManualClock::starting_at(now()),
            )
            .await
        }));
    }
    let mut failed = Vec::new();
    for task in tasks {
        if let Err(error) = task.await? {
            failed.push(error.to_string());
        }
    }
    assert_eq!(failed, Vec::<String>::new());
    assert_eq!(double_booked(pool).await?, 0);
    small.close().await;
    Ok(())
}
