use sqlx::types::Json;
use sqlx::{FromRow, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

use super::ExperimentChange;
use crate::domain::LabId;

#[derive(Clone, Debug, FromRow)]
pub(crate) struct ExperimentRow {
    pub id: Uuid,
    pub position: i32,
    pub title: String,
    pub aim: String,
    pub instructions: String,
    pub required_names: Json<Vec<String>>,
    pub device: String,
    pub minutes: i32,
    pub dataset_id: Option<String>,
    pub marks: i32,
    pub ai_help: String,
    pub solution_key: Option<String>,
    pub checks_key: Option<String>,
    pub measured_seconds: Option<i32>,
    pub measured_memory_mb: Option<i32>,
    pub measured_at: Option<OffsetDateTime>,
    pub has_draft: bool,
}

pub(crate) struct NewFields<'a> {
    pub title: &'a str,
    pub aim: &'a str,
    pub instructions: &'a str,
    pub required_names: &'a [String],
    pub device: &'static str,
    pub minutes: i32,
    pub dataset_id: Option<&'a str>,
    pub marks: i32,
    pub ai_help: &'static str,
}

#[derive(FromRow)]
pub(crate) struct ChangeRow {
    pub version: i32,
    pub from_version: i32,
    pub note: String,
    pub changes: Json<Vec<ExperimentChange>>,
    pub moved_assignments: i32,
    pub created_at: OffsetDateTime,
}

pub(crate) struct NewChange<'a> {
    pub lab: LabId,
    pub version: i32,
    pub from_version: i32,
    pub changes: &'a [ExperimentChange],
    pub note: &'a str,
    pub moved_assignments: i32,
    pub created_by: Uuid,
    pub at: OffsetDateTime,
}

const COLUMNS: &str = "e.id, e.position, e.title, e.aim, e.instructions, e.required_names, \
     e.device::text AS device, e.minutes, e.dataset_id, e.marks, e.ai_help::text AS ai_help, \
     e.solution_key, e.checks_key, e.measured_seconds, e.measured_memory_mb, e.measured_at, \
     EXISTS (SELECT 1 FROM labs_experiment_drafts d WHERE d.experiment_id = e.id) AS has_draft";

pub(crate) async fn of_version(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<Vec<ExperimentRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM labs_experiments e WHERE e.lab_id = $1 AND e.lab_version = $2 \
         ORDER BY e.position"
    ))
    .bind(lab.as_uuid())
    .bind(version)
    .fetch_all(executor)
    .await
}

pub(crate) async fn find(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
    id: Uuid,
) -> Result<Option<ExperimentRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM labs_experiments e \
         WHERE e.lab_id = $1 AND e.lab_version = $2 AND e.id = $3"
    ))
    .bind(lab.as_uuid())
    .bind(version)
    .bind(id)
    .fetch_optional(executor)
    .await
}

pub(crate) async fn version_exists(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM labs_versions WHERE lab_id = $1 AND number = $2)",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .fetch_one(executor)
    .await
}

pub(crate) async fn trial_passed(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<bool, sqlx::Error> {
    let passed: Option<bool> = sqlx::query_scalar(
        "SELECT t.outcome = 'checked' AND NOT EXISTS ( \
             SELECT 1 FROM jsonb_array_elements(t.checks) c WHERE NOT (c->>'passed')::boolean) \
         FROM labs_trials t \
         WHERE t.lab_id = $1 AND t.lab_version = $2 AND t.outcome IS NOT NULL \
           AND t.started_at >= COALESCE(( \
               SELECT max(e.updated_at) FROM labs_experiments e \
               WHERE e.lab_id = $1 AND e.lab_version = $2), '-infinity') \
         ORDER BY t.started_at DESC LIMIT 1",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .fetch_optional(executor)
    .await?;
    Ok(passed.unwrap_or(false))
}

pub(crate) async fn count(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM labs_experiments WHERE lab_id = $1 AND lab_version = $2",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .fetch_one(executor)
    .await
}

pub(crate) async fn insert(
    executor: impl PgExecutor<'_>,
    (lab, version, id): (LabId, i32, Uuid),
    fields: &NewFields<'_>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, aim, instructions, \
         required_names, device, minutes, dataset_id, marks, ai_help, created_at, updated_at) \
         SELECT $1, $2, $3, COALESCE(max(position) + 1, 0), $4, $5, $6, $7, $8::labs_device, $9, \
         $10, $11, $12::labs_ai_help, $13, $13 \
         FROM labs_experiments WHERE lab_id = $2 AND lab_version = $3",
    )
    .bind(id)
    .bind(lab.as_uuid())
    .bind(version)
    .bind(fields.title)
    .bind(fields.aim)
    .bind(fields.instructions)
    .bind(Json(fields.required_names))
    .bind(fields.device)
    .bind(fields.minutes)
    .bind(fields.dataset_id)
    .bind(fields.marks)
    .bind(fields.ai_help)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn update(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    fields: &NewFields<'_>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE labs_experiments SET title = $2, aim = $3, instructions = $4, required_names = $5, \
         device = $6::labs_device, minutes = $7, dataset_id = $8, marks = $9, \
         ai_help = $10::labs_ai_help, updated_at = $11 WHERE id = $1",
    )
    .bind(id)
    .bind(fields.title)
    .bind(fields.aim)
    .bind(fields.instructions)
    .bind(Json(fields.required_names))
    .bind(fields.device)
    .bind(fields.minutes)
    .bind(fields.dataset_id)
    .bind(fields.marks)
    .bind(fields.ai_help)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn delete(executor: impl PgExecutor<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM labs_experiments WHERE id = $1")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(())
}

pub(crate) async fn close_gap(
    executor: impl PgExecutor<'_>,
    (lab, version): (LabId, i32),
    position: i32,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE labs_experiments SET position = position - 1, updated_at = $4 \
         WHERE lab_id = $1 AND lab_version = $2 AND position > $3",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .bind(position)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn set_solution_key(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    key: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE labs_experiments SET solution_key = $2, updated_at = $3 WHERE id = $1")
        .bind(id)
        .bind(key)
        .bind(now)
        .execute(executor)
        .await?;
    Ok(())
}

pub(crate) async fn set_checks_key(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    key: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE labs_experiments SET checks_key = $2, updated_at = $3 WHERE id = $1")
        .bind(id)
        .bind(key)
        .bind(now)
        .execute(executor)
        .await?;
    Ok(())
}

pub(crate) async fn insert_copy(
    executor: impl PgExecutor<'_>,
    source: Uuid,
    (lab, version, id): (LabId, i32, Uuid),
    (solution_key, checks_key): (Option<&str>, Option<&str>),
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, aim, \
         instructions, required_names, device, minutes, dataset_id, marks, ai_help, \
         solution_key, checks_key, measured_seconds, measured_memory_mb, measured_at, \
         created_at, updated_at) \
         SELECT $1, $2, $3, position, title, aim, instructions, required_names, device, \
         minutes, dataset_id, marks, ai_help, $4, $5, measured_seconds, measured_memory_mb, \
         measured_at, $6, $6 FROM labs_experiments WHERE id = $7",
    )
    .bind(id)
    .bind(lab.as_uuid())
    .bind(version)
    .bind(solution_key)
    .bind(checks_key)
    .bind(now)
    .bind(source)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn record_measurement(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    seconds: i32,
    memory_mb: Option<i32>,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE labs_experiments SET measured_seconds = $2, measured_memory_mb = $3, \
         measured_at = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(seconds)
    .bind(memory_mb)
    .bind(at)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn draft(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<(String, String, OffsetDateTime)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT solution_key, checks_key, drafted_at FROM labs_experiment_drafts \
         WHERE experiment_id = $1",
    )
    .bind(id)
    .fetch_optional(executor)
    .await
}

pub(crate) async fn save_draft(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    (solution_key, checks_key): (&str, &str),
    by: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO labs_experiment_drafts (experiment_id, solution_key, checks_key, drafted_by, drafted_at) \
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (experiment_id) DO UPDATE \
         SET solution_key = $2, checks_key = $3, drafted_by = $4, drafted_at = $5",
    )
    .bind(id)
    .bind(solution_key)
    .bind(checks_key)
    .bind(by)
    .bind(at)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn drop_draft(executor: impl PgExecutor<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM labs_experiment_drafts WHERE experiment_id = $1")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(())
}

pub(crate) async fn acknowledge_untested(
    executor: impl PgExecutor<'_>,
    (lab, version): (LabId, i32),
    by: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE labs_versions SET untested_acknowledged_by = $3 \
         WHERE lab_id = $1 AND number = $2 AND published_at IS NULL",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .bind(by)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn latest_published_before(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<Option<i32>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT max(number) FROM labs_versions \
         WHERE lab_id = $1 AND number < $2 AND published_at IS NOT NULL",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .fetch_one(executor)
    .await
}

#[derive(sqlx::FromRow)]
pub(crate) struct MovedAssignment {
    pub(crate) id: Uuid,
    pub(crate) cohort_id: Uuid,
    pub(crate) due_at: OffsetDateTime,
}

pub(crate) async fn move_assignments(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    (from, to): (i32, i32),
    now: OffsetDateTime,
) -> Result<Vec<MovedAssignment>, sqlx::Error> {
    sqlx::query_as(
        "UPDATE labs_assignments SET version = $3, updated_at = $4 \
         WHERE lab_id = $1 AND version = $2 RETURNING id, cohort_id, due_at",
    )
    .bind(lab.as_uuid())
    .bind(from)
    .bind(to)
    .bind(now)
    .fetch_all(executor)
    .await
}

pub(crate) async fn insert_change(
    executor: impl PgExecutor<'_>,
    change: &NewChange<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO labs_version_changes (lab_id, version, from_version, changes, note, \
         moved_assignments, created_by, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(change.lab.as_uuid())
    .bind(change.version)
    .bind(change.from_version)
    .bind(Json(change.changes))
    .bind(change.note)
    .bind(change.moved_assignments)
    .bind(change.created_by)
    .bind(change.at)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn change(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<Option<ChangeRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT version, from_version, note, changes, moved_assignments, created_at \
         FROM labs_version_changes WHERE lab_id = $1 AND version = $2",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .fetch_optional(executor)
    .await
}
