use std::error::Error;

use sqlx::PgPool;
use studio_db::TestDb;
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

async fn person(pool: &PgPool) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, 'Generated tester')")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(id)
}

async fn share(pool: &PgPool) -> Result<String, sqlx::Error> {
    sqlx::query("INSERT INTO planner_gpus (id, node, gpu_index, memory_gb, role) VALUES ('lab-a', 'node-1', 0, 96, 'student_lab')")
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO planner_shares (id, gpu_id, share_index, memory_gb) VALUES ('lab-a-0', 'lab-a', 0, 24)")
        .execute(pool)
        .await?;
    Ok("lab-a-0".to_owned())
}

async fn reservation(
    pool: &PgPool,
    kind: &str,
    by: Uuid,
    from: &str,
    to: &str,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, user_id, title, starts_at, ends_at, requested_by)
         VALUES ($1, $2::planner_kind, 'confirmed', $3, 'Generated', $4::timestamptz, $5::timestamptz, $3)",
    )
    .bind(id)
    .bind(kind)
    .bind(by)
    .bind(from)
    .bind(to)
    .execute(pool)
    .await?;
    Ok(id)
}

async fn turn(
    pool: &PgPool,
    reservation: Uuid,
    share: &str,
    slot: i16,
    from: &str,
    to: &str,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_turns (id, reservation_id, share_id, slot, starts_at, ends_at)
         VALUES ($1, $2, $3, $4, $5::timestamptz, $6::timestamptz)",
    )
    .bind(id)
    .bind(reservation)
    .bind(share)
    .bind(slot)
    .bind(from)
    .bind(to)
    .execute(pool)
    .await?;
    Ok(id)
}

#[tokio::test]
async fn the_database_refuses_two_turns_on_one_seat_at_once() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let user = person(pool).await?;
    let share = share(pool).await?;
    let first = reservation(
        pool,
        "practice",
        user,
        "2027-01-04T09:00Z",
        "2027-01-04T10:00Z",
    )
    .await?;
    let second = reservation(
        pool,
        "practice",
        user,
        "2027-01-04T09:30Z",
        "2027-01-04T10:30Z",
    )
    .await?;

    turn(
        pool,
        first,
        &share,
        0,
        "2027-01-04T09:00Z",
        "2027-01-04T10:00Z",
    )
    .await?;
    let clash = turn(
        pool,
        second,
        &share,
        0,
        "2027-01-04T09:30Z",
        "2027-01-04T10:30Z",
    )
    .await;
    let beside = turn(
        pool,
        second,
        &share,
        1,
        "2027-01-04T09:30Z",
        "2027-01-04T10:30Z",
    )
    .await;

    assert!(clash.is_err());
    assert!(beside.is_ok());
    Ok(())
}

#[tokio::test]
async fn a_released_seat_can_be_given_to_someone_else() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let user = person(pool).await?;
    let share = share(pool).await?;
    let first = reservation(
        pool,
        "practice",
        user,
        "2027-01-04T09:00Z",
        "2027-01-04T10:00Z",
    )
    .await?;
    let held = turn(
        pool,
        first,
        &share,
        0,
        "2027-01-04T09:00Z",
        "2027-01-04T10:00Z",
    )
    .await?;

    sqlx::query("UPDATE planner_turns SET state = 'released' WHERE id = $1")
        .bind(held)
        .execute(pool)
        .await?;
    let again = turn(
        pool,
        first,
        &share,
        0,
        "2027-01-04T09:00Z",
        "2027-01-04T10:00Z",
    )
    .await;

    assert!(again.is_ok());
    Ok(())
}

#[tokio::test]
async fn blocked_time_refuses_turns_unless_overridden_with_a_reason() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = person(pool).await?;
    let share = share(pool).await?;
    reservation(
        pool,
        "block",
        admin,
        "2027-01-26T00:00Z",
        "2027-01-27T00:00Z",
    )
    .await?;
    let practice = reservation(
        pool,
        "practice",
        admin,
        "2027-01-26T09:00Z",
        "2027-01-26T10:00Z",
    )
    .await?;

    let refused = turn(
        pool,
        practice,
        &share,
        0,
        "2027-01-26T09:00Z",
        "2027-01-26T10:00Z",
    )
    .await;
    let no_reason = sqlx::query("UPDATE planner_reservations SET override = true WHERE id = $1")
        .bind(practice)
        .execute(pool)
        .await;
    sqlx::query(
        "UPDATE planner_reservations SET override = true, reason = 'exam re-sit' WHERE id = $1",
    )
    .bind(practice)
    .execute(pool)
    .await?;
    let allowed = turn(
        pool,
        practice,
        &share,
        0,
        "2027-01-26T09:00Z",
        "2027-01-26T10:00Z",
    )
    .await;

    assert!(refused.is_err());
    assert!(no_reason.is_err());
    assert!(allowed.is_ok());
    Ok(())
}

#[tokio::test]
async fn a_confirmed_lab_is_not_cancelled_without_a_person_and_a_reason() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let mentor = person(pool).await?;
    let cohort = Uuid::new_v4();
    sqlx::query("INSERT INTO people_cohorts (id, name, programme, year_of_study) VALUES ($1, 'Generated batch', 'BTech', 2)")
        .bind(cohort)
        .execute(pool)
        .await?;
    let lab = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, requested_by)
         VALUES ($1, 'lab', 'confirmed', $2, 'Generated lab', '2027-01-05T09:00Z', '2027-01-05T12:00Z', $3)",
    )
    .bind(lab)
    .bind(cohort)
    .bind(mentor)
    .execute(pool)
    .await?;

    let silent = sqlx::query("UPDATE planner_reservations SET state = 'cancelled' WHERE id = $1")
        .bind(lab)
        .execute(pool)
        .await;
    let named = sqlx::query(
        "UPDATE planner_reservations SET state = 'cancelled', decided_by = $2, decided_at = now(), reason = 'mentor ill' WHERE id = $1",
    )
    .bind(lab)
    .bind(mentor)
    .execute(pool)
    .await;

    assert!(silent.is_err());
    assert!(named.is_ok());
    Ok(())
}

async fn confirmed_lab(pool: &PgPool, mentor: Uuid) -> Result<Uuid, sqlx::Error> {
    let cohort = Uuid::new_v4();
    sqlx::query("INSERT INTO people_cohorts (id, name, programme, year_of_study) VALUES ($1, $2, 'BTech', 2)")
        .bind(cohort)
        .bind(format!("Generated {cohort}"))
        .execute(pool)
        .await?;
    let lab = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, requested_by, decided_by, decided_at, reason)
         VALUES ($1, 'lab', 'confirmed', $2, 'Generated lab', '2027-01-05T09:00Z', '2027-01-05T12:00Z', $3, $3, now(), 'approved')",
    )
    .bind(lab)
    .bind(cohort)
    .bind(mentor)
    .execute(pool)
    .await?;
    Ok(lab)
}

#[tokio::test]
async fn a_confirmed_lab_cannot_be_declined_deleted_or_turned_into_practice() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let mentor = person(pool).await?;
    let lab = confirmed_lab(pool, mentor).await?;

    let declined = sqlx::query("UPDATE planner_reservations SET state = 'declined' WHERE id = $1")
        .bind(lab)
        .execute(pool)
        .await;
    let stale = sqlx::query("UPDATE planner_reservations SET state = 'cancelled' WHERE id = $1")
        .bind(lab)
        .execute(pool)
        .await;
    let rekind = sqlx::query(
        "UPDATE planner_reservations SET kind = 'practice', user_id = $2 WHERE id = $1",
    )
    .bind(lab)
    .bind(mentor)
    .execute(pool)
    .await;
    let deleted = sqlx::query("DELETE FROM planner_reservations WHERE id = $1")
        .bind(lab)
        .execute(pool)
        .await;
    let finished = sqlx::query("UPDATE planner_reservations SET state = 'finished' WHERE id = $1")
        .bind(lab)
        .execute(pool)
        .await;

    assert!(declined.is_err());
    assert!(stale.is_err());
    assert!(rekind.is_err());
    assert!(deleted.is_err());
    assert!(finished.is_ok());
    Ok(())
}

#[tokio::test]
async fn a_block_cannot_be_confirmed_over_booked_turns_and_booked_turns_still_progress()
-> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = person(pool).await?;
    let share = share(pool).await?;
    let practice = reservation(
        pool,
        "practice",
        admin,
        "2027-01-26T10:00Z",
        "2027-01-26T11:00Z",
    )
    .await?;
    let held = turn(
        pool,
        practice,
        &share,
        0,
        "2027-01-26T10:00Z",
        "2027-01-26T11:00Z",
    )
    .await?;
    let block = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, title, starts_at, ends_at, requested_by)
         VALUES ($1, 'block', 'requested', 'Holiday', '2027-01-26T00:00Z', '2027-01-27T00:00Z', $2)",
    )
    .bind(block)
    .bind(admin)
    .execute(pool)
    .await?;

    let confirmed =
        sqlx::query("UPDATE planner_reservations SET state = 'confirmed' WHERE id = $1")
            .bind(block)
            .execute(pool)
            .await;
    let progressed = sqlx::query("UPDATE planner_turns SET state = 'active' WHERE id = $1")
        .bind(held)
        .execute(pool)
        .await;

    assert!(confirmed.is_err());
    assert!(progressed.is_ok());
    Ok(())
}
