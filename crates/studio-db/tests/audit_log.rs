use std::error::Error;
use std::num::NonZeroU32;

use sqlx::PgPool;
use studio_db::audit::{AuditEvent, AuditFilter, AuditId, AuditPosition, NewAuditEvent};
use studio_db::{TestDb, store};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

const ENOUGH: NonZeroU32 = NonZeroU32::MAX;

fn nine_am() -> Result<OffsetDateTime, Box<dyn Error>> {
    Ok(OffsetDateTime::from_unix_timestamp(1_796_115_600)?)
}

async fn record(
    pool: &PgPool,
    actor: Option<Uuid>,
    method: &str,
    path: &str,
    at: OffsetDateTime,
) -> Result<AuditId, Box<dyn Error>> {
    let id = AuditId::generate();
    store::begin_audit(
        pool,
        &NewAuditEvent {
            id,
            request_id: "fixture-request",
            actor,
            method,
            path,
            plugin: Some("admin"),
            at,
        },
    )
    .await?;
    store::finish_audit(pool, id, 200, at).await?;
    Ok(id)
}

fn paths(events: &[AuditEvent]) -> Vec<&str> {
    events.iter().map(|event| event.path.as_str()).collect()
}

#[tokio::test]
async fn lists_newest_first_and_narrows_by_actor_action_and_time() -> TestResult {
    let test_db = TestDb::new().await?;
    let pool = test_db.db().pool();
    let start = nine_am()?;
    let admin = Uuid::now_v7();
    let faculty = Uuid::now_v7();
    record(pool, Some(admin), "PUT", "/api/admin/settings", start).await?;
    record(
        pool,
        Some(faculty),
        "POST",
        "/api/labs/labs",
        start + Duration::minutes(5),
    )
    .await?;
    record(
        pool,
        Some(admin),
        "POST",
        "/api/admin/model-switches",
        start + Duration::minutes(10),
    )
    .await?;
    record(
        pool,
        None,
        "POST",
        "/api/auth/local/sign-in",
        start + Duration::minutes(15),
    )
    .await?;

    let everything = store::audit_events(pool, &AuditFilter::default(), None, ENOUGH).await?;
    let by_admin = AuditFilter {
        actor: Some(admin),
        ..AuditFilter::default()
    };
    let settings = AuditFilter {
        action: Some("put /API/admin"),
        ..AuditFilter::default()
    };
    let first_ten_minutes = AuditFilter {
        from: Some(start),
        to: Some(start + Duration::minutes(10)),
        ..AuditFilter::default()
    };

    assert_eq!(
        paths(&everything),
        [
            "/api/auth/local/sign-in",
            "/api/admin/model-switches",
            "/api/labs/labs",
            "/api/admin/settings"
        ]
    );
    assert_eq!(
        paths(&store::audit_events(pool, &by_admin, None, ENOUGH).await?),
        ["/api/admin/model-switches", "/api/admin/settings"]
    );
    assert_eq!(
        paths(&store::audit_events(pool, &settings, None, ENOUGH).await?),
        ["/api/admin/settings"]
    );
    assert_eq!(
        paths(&store::audit_events(pool, &first_ten_minutes, None, ENOUGH).await?),
        ["/api/labs/labs", "/api/admin/settings"]
    );
    Ok(())
}

#[tokio::test]
async fn treats_wildcards_in_the_action_as_plain_text() -> TestResult {
    let test_db = TestDb::new().await?;
    let pool = test_db.db().pool();
    let start = nine_am()?;
    record(pool, None, "POST", "/api/admin/model-switches", start).await?;
    record(pool, None, "POST", "/api/admin/model_switches", start).await?;

    let underscore = AuditFilter {
        action: Some("model_switches"),
        ..AuditFilter::default()
    };
    let percent = AuditFilter {
        action: Some("%"),
        ..AuditFilter::default()
    };

    assert_eq!(
        paths(&store::audit_events(pool, &underscore, None, ENOUGH).await?),
        ["/api/admin/model_switches"]
    );
    assert_eq!(
        store::audit_events(pool, &percent, None, ENOUGH)
            .await?
            .len(),
        0
    );
    Ok(())
}

#[tokio::test]
async fn pages_continue_after_the_last_entry_without_gaps_or_repeats() -> TestResult {
    let test_db = TestDb::new().await?;
    let pool = test_db.db().pool();
    let start = nine_am()?;
    for minute in 0..3 {
        record(
            pool,
            None,
            "PUT",
            "/api/admin/settings",
            start + Duration::minutes(minute),
        )
        .await?;
    }
    record(pool, None, "PUT", "/api/admin/settings", start).await?;
    let two = NonZeroU32::MIN.saturating_add(1);

    let all = store::audit_events(pool, &AuditFilter::default(), None, ENOUGH).await?;
    let first = store::audit_events(pool, &AuditFilter::default(), None, two).await?;
    let last = first.last().ok_or("the first page is empty")?;
    let after = AuditPosition {
        at: last.created_at,
        id: last.id,
    };
    let second = store::audit_events(pool, &AuditFilter::default(), Some(after), two).await?;

    let paged: Vec<AuditId> = first.iter().chain(&second).map(|event| event.id).collect();
    let listed: Vec<AuditId> = all.iter().map(|event| event.id).collect();
    assert_eq!(paged, listed);
    Ok(())
}

#[tokio::test]
async fn hides_refused_anonymous_calls_and_narrows_by_area_when_asked() -> TestResult {
    let test_db = TestDb::new().await?;
    let pool = test_db.db().pool();
    let start = nine_am()?;
    let admin = Uuid::now_v7();
    record(pool, Some(admin), "PUT", "/api/admin/settings", start).await?;
    let refused = AuditId::generate();
    store::begin_audit(
        pool,
        &NewAuditEvent {
            id: refused,
            request_id: "fixture-refused",
            actor: None,
            method: "POST",
            path: "/api/labs/labs",
            plugin: Some("labs"),
            at: start + Duration::minutes(1),
        },
    )
    .await?;
    store::finish_audit(pool, refused, 401, start + Duration::minutes(1)).await?;
    let signed_in = AuditId::generate();
    store::begin_audit(
        pool,
        &NewAuditEvent {
            id: signed_in,
            request_id: "fixture-sign-in",
            actor: None,
            method: "POST",
            path: "/api/auth/local/sign-in",
            plugin: None,
            at: start + Duration::minutes(2),
        },
    )
    .await?;
    store::finish_audit(pool, signed_in, 204, start + Duration::minutes(2)).await?;
    store::name_audit_actor(pool, signed_in, admin).await?;

    let shown = AuditFilter {
        hide_anonymous_refusals: true,
        ..AuditFilter::default()
    };
    let host_only = AuditFilter {
        plugin: Some(""),
        ..AuditFilter::default()
    };
    let labs = AuditFilter {
        plugin: Some("labs"),
        ..AuditFilter::default()
    };

    assert_eq!(
        paths(&store::audit_events(pool, &shown, None, ENOUGH).await?),
        ["/api/auth/local/sign-in", "/api/admin/settings"]
    );
    assert_eq!(
        paths(&store::audit_events(pool, &host_only, None, ENOUGH).await?),
        ["/api/auth/local/sign-in"]
    );
    assert_eq!(
        paths(&store::audit_events(pool, &labs, None, ENOUGH).await?),
        ["/api/labs/labs"]
    );
    let everything = store::audit_events(pool, &AuditFilter::default(), None, ENOUGH).await?;
    assert_eq!(
        everything.first().and_then(|event| event.actor),
        Some(admin)
    );
    Ok(())
}
