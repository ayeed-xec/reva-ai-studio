use std::error::Error;

use sqlx::PgPool;
use studio_db::TestDb;
use studio_planner::seats::store;
use studio_server::planner::PlannerDirectory;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

fn start() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_798_790_400).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn at(minute: i64) -> OffsetDateTime {
    start() + Duration::minutes(minute)
}

struct World {
    database: TestDb,
    lab: Uuid,
    reservation: Uuid,
}

impl World {
    fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }
}

async fn person(pool: &PgPool) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, 'Generated tester', $2)")
        .bind(id)
        .bind(format!("{}@example.org", id.simple()))
        .execute(pool)
        .await?;
    Ok(id)
}

async fn lab(ends: i64) -> Result<World, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    sqlx::query("INSERT INTO planner_gpus (id, node, gpu_index, memory_gb, role) VALUES ('lab-a', 'node-1', 0, 96, 'student_lab')")
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO planner_shares (id, gpu_id, share_index, memory_gb) VALUES ('lab-a-0', 'lab-a', 0, 24)")
        .execute(pool)
        .await?;
    let cohort = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO people_cohorts (id, name, year_of_study) VALUES ($1, 'Generated batch', 1)",
    )
    .bind(cohort)
    .execute(pool)
    .await?;
    let mentor = person(pool).await?;
    let (lab, reservation) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, requested_by, lab_id, lab_version) \
         VALUES ($1, 'lab', 'confirmed', $2, 'Generated lab', $3, $4, $5, $6, 1)",
    )
    .bind(reservation)
    .bind(cohort)
    .bind(at(-10))
    .bind(at(ends))
    .bind(mentor)
    .bind(lab)
    .execute(pool)
    .await?;
    Ok(World {
        database,
        lab,
        reservation,
    })
}

async fn turn(
    world: &World,
    user: Uuid,
    slot: i16,
    from: i64,
    to: i64,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_turns (id, reservation_id, user_id, share_id, slot, starts_at, ends_at) \
         VALUES ($1, $2, $3, 'lab-a-0', $4, $5, $6)",
    )
    .bind(id)
    .bind(world.reservation)
    .bind(user)
    .bind(slot)
    .bind(at(from))
    .bind(at(to))
    .execute(world.pool())
    .await?;
    Ok(id)
}

async fn state(pool: &PgPool, turn: Uuid) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT state::text FROM planner_turns WHERE id = $1")
        .bind(turn)
        .fetch_one(pool)
        .await
}

async fn events(pool: &PgPool, turn: Uuid) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT kind FROM planner_seat_events WHERE turn_id = $1 ORDER BY at, kind")
        .bind(turn)
        .fetch_all(pool)
        .await
}

async fn tick(world: &World, minute: i64) -> Result<(), Box<dyn Error>> {
    store::tick(world.pool(), &PlannerDirectory, at(minute)).await?;
    Ok(())
}

#[tokio::test]
async fn a_missed_turn_goes_to_the_student_waiting_after_five_minutes() -> TestResult {
    let world = lab(120).await?;
    let pool = world.pool();
    let (present, absent, late) = (
        person(pool).await?,
        person(pool).await?,
        person(pool).await?,
    );
    let here = turn(&world, present, 0, 0, 30).await?;
    let gone = turn(&world, absent, 1, 0, 30).await?;
    let missed_earlier = turn(&world, late, 2, -10, -5).await?;
    sqlx::query("UPDATE planner_turns SET state = 'missed' WHERE id = $1")
        .bind(missed_earlier)
        .execute(pool)
        .await?;

    tick(&world, -5).await?;
    assert_eq!(state(pool, here).await?, "notified");
    tick(&world, 0).await?;
    assert_eq!(state(pool, here).await?, "active");
    let seen = store::seen(pool, &PlannerDirectory, present, world.lab, at(1)).await?;
    assert_eq!(seen.turn.map(|turn| turn.gpu_gb), Some(6));
    assert_eq!(seen.lab_ends_at, Some(at(120)));
    assert!(store::wait(pool, late, world.lab, at(2)).await?);

    tick(&world, 4).await?;
    assert_eq!(state(pool, gone).await?, "active");
    tick(&world, 5).await?;
    assert_eq!(state(pool, gone).await?, "missed");
    assert_eq!(state(pool, here).await?, "active");
    assert_eq!(events(pool, gone).await?, ["missed", "reassigned"]);
    let given = store::seen(pool, &PlannerDirectory, late, world.lab, at(6)).await?;
    let given = given.turn.ok_or("the waiting student got no seat")?;
    assert_eq!((given.starts_at, given.ends_at), (at(5), at(30)));
    let waiting: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM planner_seat_waiting")
        .fetch_one(pool)
        .await?;
    assert_eq!(waiting, 0);
    Ok(())
}

#[tokio::test]
async fn a_disconnected_student_keeps_the_seat_for_the_hold_then_loses_it() -> TestResult {
    let world = lab(120).await?;
    let pool = world.pool();
    let student = person(pool).await?;
    let seat = turn(&world, student, 0, 0, 30).await?;
    tick(&world, 0).await?;
    store::seen(pool, &PlannerDirectory, student, world.lab, at(2)).await?;
    tick(&world, 7).await?;
    assert_eq!(state(pool, seat).await?, "active");
    tick(&world, 8).await?;
    assert_eq!(state(pool, seat).await?, "released");
    assert_eq!(events(pool, seat).await?, ["joined", "left"]);
    Ok(())
}

#[tokio::test]
async fn giving_the_seat_back_frees_it_for_the_next_student() -> TestResult {
    let world = lab(120).await?;
    let pool = world.pool();
    let (done, waiting) = (person(pool).await?, person(pool).await?);
    let seat = turn(&world, done, 0, 0, 30).await?;
    let old = turn(&world, waiting, 1, -10, -1).await?;
    sqlx::query("UPDATE planner_turns SET state = 'finished' WHERE id = $1")
        .bind(old)
        .execute(pool)
        .await?;
    tick(&world, 0).await?;
    store::seen(pool, &PlannerDirectory, done, world.lab, at(1)).await?;
    assert!(store::wait(pool, waiting, world.lab, at(2)).await?);
    assert!(!store::give_back(pool, waiting, world.lab, at(3)).await?);

    assert!(store::give_back(pool, done, world.lab, at(10)).await?);
    assert_eq!(state(pool, seat).await?, "released");
    assert_eq!(
        events(pool, seat).await?,
        ["joined", "gave_back", "reassigned"]
    );
    let next = store::seen(pool, &PlannerDirectory, waiting, world.lab, at(11)).await?;
    assert!(next.turn.is_some());
    let none = store::seen(pool, &PlannerDirectory, done, world.lab, at(11)).await?;
    assert!(none.turn.is_none());
    Ok(())
}

#[tokio::test]
async fn gpu_access_ends_with_the_lab_even_inside_a_turn() -> TestResult {
    let world = lab(20).await?;
    let pool = world.pool();
    let student = person(pool).await?;
    let seat = turn(&world, student, 0, 0, 30).await?;
    tick(&world, 0).await?;
    store::seen(pool, &PlannerDirectory, student, world.lab, at(1)).await?;
    store::seen(pool, &PlannerDirectory, student, world.lab, at(18)).await?;
    tick(&world, 19).await?;
    assert_eq!(state(pool, seat).await?, "active");
    tick(&world, 20).await?;
    assert_eq!(state(pool, seat).await?, "finished");
    assert!(!store::any_live(pool, at(31)).await?);
    assert!(!store::wait(pool, student, world.lab, at(21)).await?);
    Ok(())
}
