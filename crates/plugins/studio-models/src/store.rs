use sqlx::types::Json;
use sqlx::{PgExecutor, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{Audience, EngineState, ModelState, RequestState, Source};
use crate::files::check::{Check, ModelFile};

pub(crate) const ONE_LIVE_PER_BOOKING: &str = "models_engines_one_live_per_booking_idx";
pub(crate) const ONE_LIVE_PER_MODEL: &str = "models_engines_one_live_per_model_idx";
pub(crate) const ONE_OPEN_PER_MODEL: &str = "models_requests_one_open_per_model_idx";
pub(crate) const ONE_SERVED_NAME: &str = "models_requests_one_served_name_idx";
pub(crate) const ONE_SLUG: &str = "models_entries_owner_id_slug_key";

#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct EntryRow {
    pub(crate) id: Uuid,
    pub(crate) owner_id: Uuid,
    pub(crate) name: String,
    pub(crate) slug: String,
    pub(crate) source: Source,
    pub(crate) repository: Option<String>,
    pub(crate) revision: Option<String>,
    pub(crate) state: ModelState,
    pub(crate) problem: Option<String>,
    pub(crate) bytes: i64,
    pub(crate) architecture: Option<String>,
    pub(crate) gpu_gib: Option<i32>,
    pub(crate) checks: Json<Vec<Check>>,
    pub(crate) created_at: OffsetDateTime,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct FileRow {
    pub(crate) path: String,
    pub(crate) bytes: i64,
    pub(crate) received: i64,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct EngineRow {
    pub(crate) id: Uuid,
    pub(crate) model_id: Uuid,
    pub(crate) owner_id: Uuid,
    pub(crate) booking_id: Uuid,
    pub(crate) slice: String,
    pub(crate) namespace: String,
    pub(crate) workload: String,
    pub(crate) served_name: String,
    pub(crate) state: EngineState,
    pub(crate) address: Option<String>,
    pub(crate) problem: Option<String>,
    pub(crate) started_at: OffsetDateTime,
    pub(crate) ends_at: OffsetDateTime,
    pub(crate) stopped_at: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct RequestRow {
    pub(crate) id: Uuid,
    pub(crate) model_id: Uuid,
    pub(crate) owner_id: Uuid,
    pub(crate) name: String,
    pub(crate) served_name: String,
    pub(crate) source: String,
    pub(crate) licence: String,
    pub(crate) audience: Audience,
    pub(crate) reason: String,
    pub(crate) state: RequestState,
    pub(crate) tier: String,
    pub(crate) note: Option<String>,
    pub(crate) problem: Option<String>,
    pub(crate) decided_at: Option<OffsetDateTime>,
    pub(crate) created_at: OffsetDateTime,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct EventRow {
    pub(crate) actor_id: Option<Uuid>,
    pub(crate) action: String,
    pub(crate) detail: String,
    pub(crate) at: OffsetDateTime,
}

pub(crate) struct NewEntry<'a> {
    pub(crate) id: Uuid,
    pub(crate) owner: Uuid,
    pub(crate) name: &'a str,
    pub(crate) slug: &'a str,
    pub(crate) source: Source,
    pub(crate) repository: Option<&'a str>,
    pub(crate) revision: Option<&'a str>,
    pub(crate) state: ModelState,
    pub(crate) bytes: i64,
    pub(crate) at: OffsetDateTime,
}

pub(crate) struct Inspected<'a> {
    pub(crate) state: ModelState,
    pub(crate) problem: Option<&'a str>,
    pub(crate) architecture: Option<&'a str>,
    pub(crate) gpu_gib: Option<i32>,
    pub(crate) checks: &'a [Check],
}

pub(crate) struct EngineChange<'a> {
    pub(crate) state: EngineState,
    pub(crate) address: Option<&'a str>,
    pub(crate) problem: Option<&'a str>,
    pub(crate) stopped_at: Option<OffsetDateTime>,
}

pub(crate) struct RequestChange<'a> {
    pub(crate) from: RequestState,
    pub(crate) to: RequestState,
    pub(crate) note: Option<&'a str>,
    pub(crate) problem: Option<&'a str>,
    pub(crate) copy_workload: Option<&'a str>,
    pub(crate) decided_by: Option<Uuid>,
    pub(crate) at: OffsetDateTime,
}

pub(crate) struct NewEvent<'a> {
    pub(crate) model: Uuid,
    pub(crate) request: Option<Uuid>,
    pub(crate) actor: Option<Uuid>,
    pub(crate) action: &'a str,
    pub(crate) detail: &'a str,
    pub(crate) at: OffsetDateTime,
}

pub(crate) fn violates(error: &sqlx::Error, constraint: &str) -> bool {
    error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::constraint)
        == Some(constraint)
}

const ENTRY_COLUMNS: &str = "id, owner_id, name, slug, source, repository, revision, state, problem, bytes, architecture, gpu_gib, checks, created_at";
const ENGINE_COLUMNS: &str = "id, model_id, owner_id, booking_id, slice, namespace, workload, served_name, state, address, problem, started_at, ends_at, stopped_at";
const REQUEST_COLUMNS: &str = "id, model_id, owner_id, name, served_name, source, licence, audience, reason, state, tier, note, problem, decided_at, created_at";

pub(crate) async fn insert_entry(
    transaction: &mut Transaction<'_, Postgres>,
    entry: &NewEntry<'_>,
    files: &[ModelFile],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO models_entries (id, owner_id, name, slug, source, repository, revision, state, bytes, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)",
    )
    .bind(entry.id)
    .bind(entry.owner)
    .bind(entry.name)
    .bind(entry.slug)
    .bind(entry.source)
    .bind(entry.repository)
    .bind(entry.revision)
    .bind(entry.state)
    .bind(entry.bytes)
    .bind(entry.at)
    .execute(&mut **transaction)
    .await?;
    for file in files {
        sqlx::query("INSERT INTO models_files (model_id, path, bytes) VALUES ($1, $2, $3)")
            .bind(entry.id)
            .bind(&file.path)
            .bind(i64::try_from(file.bytes).unwrap_or(i64::MAX))
            .execute(&mut **transaction)
            .await?;
    }
    Ok(())
}

pub(crate) async fn entry(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<EntryRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {ENTRY_COLUMNS} FROM models_entries WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(executor)
    .await
}

pub(crate) async fn entries_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<EntryRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {ENTRY_COLUMNS} FROM models_entries WHERE owner_id = $1 ORDER BY created_at DESC"
    ))
    .bind(owner)
    .fetch_all(executor)
    .await
}

pub(crate) async fn lock_owner(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('models_entries:' || $1::text, 0))")
        .bind(owner)
        .execute(executor)
        .await
        .map(drop)
}

pub(crate) async fn used_bytes(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(bytes), 0)::bigint FROM models_entries WHERE owner_id = $1",
    )
    .bind(owner)
    .fetch_one(executor)
    .await
}

pub(crate) async fn files_of(
    executor: impl PgExecutor<'_>,
    model: Uuid,
) -> Result<Vec<FileRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT path, bytes, received FROM models_files WHERE model_id = $1 ORDER BY path",
    )
    .bind(model)
    .fetch_all(executor)
    .await
}

pub(crate) async fn set_received(
    executor: impl PgExecutor<'_>,
    model: Uuid,
    path: &str,
    received: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE models_files SET received = $3 WHERE model_id = $1 AND path = $2")
        .bind(model)
        .bind(path)
        .bind(received)
        .execute(executor)
        .await
        .map(drop)
}

pub(crate) async fn set_state(
    executor: impl PgExecutor<'_>,
    model: Uuid,
    state: ModelState,
    problem: Option<&str>,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE models_entries SET state = $2, problem = $3, updated_at = $4 WHERE id = $1")
        .bind(model)
        .bind(state)
        .bind(problem)
        .bind(at)
        .execute(executor)
        .await
        .map(drop)
}

pub(crate) async fn record_inspection(
    executor: impl PgExecutor<'_>,
    model: Uuid,
    inspected: &Inspected<'_>,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE models_entries
         SET state = $2, problem = $3, architecture = $4, gpu_gib = $5, checks = $6, updated_at = $7
         WHERE id = $1",
    )
    .bind(model)
    .bind(inspected.state)
    .bind(inspected.problem)
    .bind(inspected.architecture)
    .bind(inspected.gpu_gib)
    .bind(Json(inspected.checks))
    .bind(at)
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn forget_closed_requests(
    executor: impl PgExecutor<'_>,
    model: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM models_requests WHERE model_id = $1 AND state IN ('declined', 'withdrawn', 'unpublished')",
    )
    .bind(model)
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn remove_entry(
    executor: impl PgExecutor<'_>,
    model: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM models_entries WHERE id = $1")
        .bind(model)
        .execute(executor)
        .await
        .map(drop)
}

pub(crate) async fn insert_engine(
    executor: impl PgExecutor<'_>,
    engine: &EngineRow,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO models_engines (id, model_id, owner_id, booking_id, slice, namespace, workload, served_name, state, address, problem, started_at, ends_at, stopped_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
    )
    .bind(engine.id)
    .bind(engine.model_id)
    .bind(engine.owner_id)
    .bind(engine.booking_id)
    .bind(&engine.slice)
    .bind(&engine.namespace)
    .bind(&engine.workload)
    .bind(&engine.served_name)
    .bind(engine.state)
    .bind(&engine.address)
    .bind(&engine.problem)
    .bind(engine.started_at)
    .bind(engine.ends_at)
    .bind(engine.stopped_at)
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn live_engines_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<EngineRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {ENGINE_COLUMNS} FROM models_engines WHERE owner_id = $1 AND state IN ('starting', 'running') ORDER BY started_at"
    ))
    .bind(owner)
    .fetch_all(executor)
    .await
}

pub(crate) async fn engine(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<EngineRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {ENGINE_COLUMNS} FROM models_engines WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(executor)
    .await
}

pub(crate) async fn live_engine_of_model(
    executor: impl PgExecutor<'_>,
    model: Uuid,
) -> Result<Option<EngineRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {ENGINE_COLUMNS} FROM models_engines WHERE model_id = $1 AND state IN ('starting', 'running')"
    ))
    .bind(model)
    .fetch_optional(executor)
    .await
}

pub(crate) async fn running_engine(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    served_name: &str,
    now: OffsetDateTime,
) -> Result<Option<EngineRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {ENGINE_COLUMNS} FROM models_engines
         WHERE owner_id = $1 AND served_name = $2 AND state = 'running' AND ends_at > $3 AND address IS NOT NULL"
    ))
    .bind(owner)
    .bind(served_name)
    .bind(now)
    .fetch_optional(executor)
    .await
}

pub(crate) async fn change_engine(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    from: EngineState,
    change: &EngineChange<'_>,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE models_engines SET state = $3, address = $4, problem = $5, stopped_at = $6
         WHERE id = $1 AND state = $2",
    )
    .bind(id)
    .bind(from)
    .bind(change.state)
    .bind(change.address)
    .bind(change.problem)
    .bind(change.stopped_at)
    .execute(executor)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn insert_request(
    executor: impl PgExecutor<'_>,
    request: &RequestRow,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO models_requests (id, model_id, owner_id, name, served_name, source, licence, audience, reason, state, tier, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12)",
    )
    .bind(request.id)
    .bind(request.model_id)
    .bind(request.owner_id)
    .bind(&request.name)
    .bind(&request.served_name)
    .bind(&request.source)
    .bind(&request.licence)
    .bind(request.audience)
    .bind(&request.reason)
    .bind(request.state)
    .bind(&request.tier)
    .bind(request.created_at)
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<RequestRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {REQUEST_COLUMNS} FROM models_requests WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(executor)
    .await
}

pub(crate) async fn requests_of_model(
    executor: impl PgExecutor<'_>,
    model: Uuid,
) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {REQUEST_COLUMNS} FROM models_requests WHERE model_id = $1 ORDER BY created_at DESC"
    ))
    .bind(model)
    .fetch_all(executor)
    .await
}

pub(crate) async fn requests_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {REQUEST_COLUMNS} FROM models_requests WHERE owner_id = $1 ORDER BY created_at DESC"
    ))
    .bind(owner)
    .fetch_all(executor)
    .await
}

pub(crate) async fn requests_to_review(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {REQUEST_COLUMNS} FROM models_requests
         WHERE state IN ('waiting', 'copying', 'approved', 'published')
         ORDER BY created_at"
    ))
    .fetch_all(executor)
    .await
}

pub(crate) async fn change_request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    change: &RequestChange<'_>,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE models_requests
         SET state = $3,
             note = COALESCE($4, note),
             problem = $5,
             copy_workload = COALESCE($6, copy_workload),
             decided_by = COALESCE($7, decided_by),
             decided_at = CASE WHEN $7::uuid IS NULL THEN decided_at ELSE $8 END,
             updated_at = $8
         WHERE id = $1 AND state = $2",
    )
    .bind(id)
    .bind(change.from)
    .bind(change.to)
    .bind(change.note)
    .bind(change.problem)
    .bind(change.copy_workload)
    .bind(change.decided_by)
    .bind(change.at)
    .execute(executor)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn withheld(
    executor: impl PgExecutor<'_>,
    served_name: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM models_requests WHERE served_name = $1 AND state = 'unpublished')
            AND NOT EXISTS (SELECT 1 FROM models_requests WHERE served_name = $1 AND state IN ('approved', 'published'))",
    )
    .bind(served_name)
    .fetch_one(executor)
    .await
}

pub(crate) async fn insert_event(
    executor: impl PgExecutor<'_>,
    event: &NewEvent<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO models_events (id, model_id, request_id, actor_id, action, detail, at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(Uuid::now_v7())
    .bind(event.model)
    .bind(event.request)
    .bind(event.actor)
    .bind(event.action)
    .bind(event.detail)
    .bind(event.at)
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn events_of(
    executor: impl PgExecutor<'_>,
    model: Uuid,
) -> Result<Vec<EventRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT actor_id, action, detail, at FROM models_events WHERE model_id = $1 ORDER BY at DESC LIMIT 100",
    )
    .bind(model)
    .fetch_all(executor)
    .await
}
