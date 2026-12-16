use std::error::Error;

use sqlx::PgPool;
use studio_db::TestDb;
use studio_planner::error::PlannerError;
use studio_planner::gpus::store as gpus;
use studio_planner::gpus::{GpuForm, GpuRole, ShareChange};
use studio_planner::service::{self, Actor, Ctx};
use studio_planner::settings::PlannerSettings;
use studio_server::planner::PlannerDirectory;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

fn now() -> OffsetDateTime {
    OffsetDateTime::parse("2027-01-01T08:00:00Z", &Rfc3339).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn ctx(pool: &PgPool) -> Ctx<'_> {
    Ctx {
        pool,
        directory: &PlannerDirectory,
    }
}

async fn admin(pool: &PgPool) -> Result<Actor, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, 'Generated tester', $2)")
        .bind(id)
        .bind(format!("{}@example.org", id.simple()))
        .execute(pool)
        .await?;
    Ok(Actor { id, manager: true })
}

fn form(id: &str, index: u32, role: GpuRole) -> GpuForm {
    GpuForm {
        id: id.to_owned(),
        node: "node-1".to_owned(),
        gpu_index: index,
        memory_gb: 96,
        role,
        in_service: true,
        override_reason: None,
    }
}

async fn confirmed_turn(pool: &PgPool, user: Uuid, share: &str) -> Result<(), sqlx::Error> {
    let reservation = Uuid::new_v4();
    let starts = now() + Duration::days(2);
    let ends = starts + Duration::hours(1);
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, user_id, title, starts_at, ends_at, requested_by)
         VALUES ($1, 'personal', 'confirmed', $2, 'Generated booking', $3, $4, $2)",
    )
    .bind(reservation)
    .bind(user)
    .bind(starts)
    .bind(ends)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO planner_turns (id, reservation_id, user_id, share_id, slot, starts_at, ends_at)
         VALUES ($1, $2, $3, $4, 0, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(reservation)
    .bind(user)
    .bind(share)
    .bind(starts)
    .bind(ends)
    .execute(pool)
    .await?;
    Ok(())
}

async fn audits_like(pool: &PgPool, actor: Uuid, pattern: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE plugin = 'planner' AND actor_id = $1 AND request_id LIKE $2",
    )
    .bind(actor)
    .bind(pattern)
    .fetch_one(pool)
    .await
}

#[tokio::test]
async fn adding_a_lab_gpu_makes_shares_from_settings() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    let lab = gpus::add(
        ctx(pool),
        admin,
        &form("lab-a", 0, GpuRole::StudentLab),
        now(),
    )
    .await?;
    let answers = gpus::add(
        ctx(pool),
        admin,
        &form("answers-a", 1, GpuRole::AiAnswers),
        now(),
    )
    .await?;

    assert_eq!(lab.shares.len(), 4);
    assert!(
        lab.shares
            .iter()
            .all(|share| share.memory_gb == 24 && share.in_service)
    );
    assert_eq!(answers.shares.len(), 1);
    let again = gpus::add(
        ctx(pool),
        admin,
        &form("lab-b", 0, GpuRole::StudentLab),
        now(),
    )
    .await;
    assert!(matches!(again, Err(PlannerError::Conflict(_))));
    let mut bad = form("Bad Name", 3, GpuRole::Research);
    bad.memory_gb = 0;
    assert!(matches!(
        gpus::add(ctx(pool), admin, &bad, now()).await,
        Err(PlannerError::Invalid(_))
    ));
    Ok(())
}

#[tokio::test]
async fn a_share_with_confirmed_turns_is_kept_unless_overridden_with_a_reason() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    gpus::add(
        ctx(pool),
        admin,
        &form("lab-a", 0, GpuRole::StudentLab),
        now(),
    )
    .await?;
    confirmed_turn(pool, admin.id, "lab-a-3").await?;

    let plain = ShareChange {
        in_service: Some(false),
        override_reason: None,
    };
    let refused = gpus::change_share(ctx(pool), admin, "lab-a-3", &plain, now()).await;
    assert!(matches!(refused, Err(PlannerError::Conflict(_))));

    let settings = PlannerSettings {
        shares_per_lab_gpu: 3,
        ..PlannerSettings::default()
    };
    service::save_settings(ctx(pool), admin, &settings, now()).await?;
    let shrink = gpus::regenerate(ctx(pool), admin, "lab-a", &ShareChange::default(), now()).await;
    assert!(matches!(shrink, Err(PlannerError::Conflict(_))));

    let off = gpus::edit(
        ctx(pool),
        admin,
        "lab-a",
        &GpuForm {
            in_service: false,
            ..form("lab-a", 0, GpuRole::StudentLab)
        },
        now(),
    )
    .await;
    assert!(matches!(off, Err(PlannerError::Conflict(_))));

    let overridden = ShareChange {
        in_service: Some(false),
        override_reason: Some("Card replaced".to_owned()),
    };
    let changed = gpus::change_share(ctx(pool), admin, "lab-a-3", &overridden, now()).await?;
    assert_eq!(changed.stranded.len(), 1);
    let gpu = changed.gpu;
    let share = gpu.shares.iter().find(|share| share.id == "lab-a-3");
    assert_eq!(share.map(|share| share.in_service), Some(false));
    assert_eq!(share.map(|share| share.booked_turns), Some(1));
    let turns: i64 =
        sqlx::query_scalar("SELECT count(*) FROM planner_turns WHERE state = 'planned'")
            .fetch_one(pool)
            .await?;
    assert_eq!(turns, 1);
    assert_eq!(audits_like(pool, admin.id, "%Card replaced").await?, 1);
    let plannable = service::plannable_shares(ctx(pool)).await?;
    assert!(!plannable.contains(&"lab-a-3".to_owned()));
    assert!(plannable.contains(&"lab-a-0".to_owned()));

    let gpu = gpus::regenerate(
        ctx(pool),
        admin,
        "lab-a",
        &ShareChange {
            in_service: None,
            override_reason: Some("Keep three".to_owned()),
        },
        now(),
    )
    .await?
    .gpu;
    assert_eq!(
        gpu.shares.iter().filter(|share| share.in_service).count(),
        3
    );
    let back = gpus::regenerate(ctx(pool), admin, "lab-a", &ShareChange::default(), now()).await;
    assert!(matches!(back, Err(PlannerError::Conflict(_))));
    Ok(())
}

#[tokio::test]
async fn changing_a_gpu_role_is_audited() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    gpus::add(
        ctx(pool),
        admin,
        &form("gpu-a", 0, GpuRole::StudentLab),
        now(),
    )
    .await?;
    let changed = gpus::edit(
        ctx(pool),
        admin,
        "gpu-a",
        &form("gpu-a", 0, GpuRole::Research),
        now(),
    )
    .await?
    .gpu;
    assert_eq!(changed.role, GpuRole::Research);
    assert_eq!(
        audits_like(pool, admin.id, "%role: student_lab became research").await?,
        1
    );
    Ok(())
}

#[tokio::test]
async fn settings_round_trip_and_refuse_out_of_range_values() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    let settings = PlannerSettings {
        labs_borrow_research_gpu: true,
        practice_minutes_per_week: 90,
        ..PlannerSettings::default()
    };
    service::save_settings(ctx(pool), admin, &settings, now()).await?;
    assert_eq!(service::settings(ctx(pool)).await?, settings);
    let mut wrong = settings.clone();
    wrong.approval_threshold_percent = 0;
    let refused = service::save_settings(ctx(pool), admin, &wrong, now()).await;
    assert!(matches!(refused, Err(PlannerError::Invalid(_))));
    assert_eq!(service::settings(ctx(pool)).await?, settings);
    Ok(())
}

#[tokio::test]
async fn a_role_change_that_strands_booked_turns_needs_a_reason() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    gpus::add(
        ctx(pool),
        admin,
        &form("lab-a", 0, GpuRole::StudentLab),
        now(),
    )
    .await?;
    confirmed_turn(pool, admin.id, "lab-a-0").await?;
    let refused = gpus::edit(
        ctx(pool),
        admin,
        "lab-a",
        &form("lab-a", 0, GpuRole::Research),
        now(),
    )
    .await;
    assert!(matches!(refused, Err(PlannerError::Conflict(_))));
    let to_answers = gpus::edit(
        ctx(pool),
        admin,
        "lab-a",
        &form("lab-a", 0, GpuRole::AiAnswers),
        now(),
    )
    .await;
    assert!(matches!(to_answers, Err(PlannerError::Conflict(_))));
    let overridden = gpus::edit(
        ctx(pool),
        admin,
        "lab-a",
        &GpuForm {
            override_reason: Some("Research term starts".to_owned()),
            ..form("lab-a", 0, GpuRole::Research)
        },
        now(),
    )
    .await?
    .gpu;
    assert_eq!(overridden.role, GpuRole::Research);
    assert_eq!(
        audits_like(pool, admin.id, "%Research term starts").await?,
        1
    );
    let turns: i64 =
        sqlx::query_scalar("SELECT count(*) FROM planner_turns WHERE state = 'planned'")
            .fetch_one(pool)
            .await?;
    assert_eq!(turns, 1);
    Ok(())
}

#[tokio::test]
async fn memory_below_the_shares_and_duplicate_places_are_refused() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    gpus::add(
        ctx(pool),
        admin,
        &form("lab-a", 0, GpuRole::StudentLab),
        now(),
    )
    .await?;
    gpus::add(
        ctx(pool),
        admin,
        &form("lab-b", 1, GpuRole::StudentLab),
        now(),
    )
    .await?;
    let smaller = gpus::edit(
        ctx(pool),
        admin,
        "lab-a",
        &GpuForm {
            memory_gb: 80,
            ..form("lab-a", 0, GpuRole::StudentLab)
        },
        now(),
    )
    .await;
    assert!(matches!(smaller, Err(PlannerError::Invalid(_))));
    let clash = gpus::edit(
        ctx(pool),
        admin,
        "lab-b",
        &form("lab-b", 0, GpuRole::StudentLab),
        now(),
    )
    .await;
    assert!(matches!(clash, Err(PlannerError::Conflict(_))));
    let high = gpus::add(
        ctx(pool),
        admin,
        &form("lab-c", 256, GpuRole::StudentLab),
        now(),
    )
    .await;
    assert!(matches!(high, Err(PlannerError::Invalid(_))));
    Ok(())
}

#[tokio::test]
async fn regenerating_keeps_a_retired_share_retired() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    gpus::add(
        ctx(pool),
        admin,
        &form("lab-a", 0, GpuRole::StudentLab),
        now(),
    )
    .await?;
    let off = ShareChange {
        in_service: Some(false),
        override_reason: None,
    };
    gpus::change_share(ctx(pool), admin, "lab-a-1", &off, now())
        .await?
        .gpu;
    let gpu = gpus::regenerate(ctx(pool), admin, "lab-a", &ShareChange::default(), now())
        .await?
        .gpu;
    let share = gpu.shares.iter().find(|share| share.id == "lab-a-1");
    assert_eq!(share.map(|share| share.in_service), Some(false));
    Ok(())
}
