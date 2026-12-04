use serde::Serialize;
use sqlx::PgExecutor;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{Engine, RunState};
use crate::job::JobManifest;
use crate::run::RunId;
use crate::store::TrackedRun;
use crate::template::Template;

const ONE_ACTIVE_CLASS_RUN: &str = "finetune_runs_one_active_class_run_idx";
const ONE_NAME_PER_OWNER: &str = "finetune_datasets_owner_id_name_key";

pub(crate) struct NewClassRun<'a> {
    pub(crate) id: RunId,
    pub(crate) owner: Uuid,
    pub(crate) name: &'a str,
    pub(crate) base_model: &'a str,
    pub(crate) dataset: &'a str,
    pub(crate) lora_rank: i32,
    pub(crate) epochs: i32,
    pub(crate) micro_batch: i32,
    pub(crate) seq_len: i32,
    pub(crate) reserved_mib: i32,
    pub(crate) namespace: &'a str,
    pub(crate) queued_at: OffsetDateTime,
}

pub(crate) struct WaitingRun {
    pub(crate) id: RunId,
    pub(crate) owner_id: Uuid,
    pub(crate) base_model: String,
    pub(crate) dataset: String,
    pub(crate) lora_rank: i32,
    pub(crate) epochs: i32,
    pub(crate) micro_batch: i32,
    pub(crate) seq_len: i32,
    pub(crate) reserved_mib: i32,
    pub(crate) started_at: OffsetDateTime,
}

pub(crate) struct AdmittedRun {
    pub(crate) class_slice: i16,
    pub(crate) reserved_mib: i32,
    pub(crate) admitted_at: OffsetDateTime,
    pub(crate) time_limit_minutes: i32,
}

pub(crate) struct Admission<'a> {
    pub(crate) id: RunId,
    pub(crate) slice: i16,
    pub(crate) minutes: i32,
    pub(crate) job_spec: &'a JobManifest,
    pub(crate) at: OffsetDateTime,
}

pub(crate) struct NewDataset<'a> {
    pub(crate) id: Uuid,
    pub(crate) owner: Uuid,
    pub(crate) name: &'a str,
    pub(crate) content: &'a str,
    pub(crate) examples: i32,
    pub(crate) bytes: i32,
    pub(crate) at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct DatasetSummary {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) examples: i32,
    pub(crate) bytes: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) struct WindowRow {
    pub(crate) id: Uuid,
    pub(crate) batch_id: Uuid,
    pub(crate) opened_by: Uuid,
    pub(crate) starts_at: OffsetDateTime,
    pub(crate) ends_at: OffsetDateTime,
}

pub(crate) async fn try_admission_lock(executor: impl PgExecutor<'_>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT pg_try_advisory_xact_lock(hashtext('finetune.class_admission')) AS "locked!""#
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn insert_waiting_run(
    executor: impl PgExecutor<'_>,
    run: &NewClassRun<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO finetune_runs (id, owner_id, name, template, base_model, dataset, lora_rank,
                                    epochs, micro_batch, seq_len, reserved_mib, namespace, state,
                                    started_at)
         VALUES ($1, $2, $3, 'qlora', $4, $5, $6, $7, $8, $9, $10, $11, 'waiting', $12)",
        run.id.as_uuid(),
        run.owner,
        run.name,
        run.base_model,
        run.dataset,
        run.lora_rank,
        run.epochs,
        run.micro_batch,
        run.seq_len,
        run.reserved_mib,
        run.namespace,
        run.queued_at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) fn is_second_active_run(error: &sqlx::Error) -> bool {
    violates(error, ONE_ACTIVE_CLASS_RUN)
}

pub(crate) fn is_second_dataset_name(error: &sqlx::Error) -> bool {
    violates(error, ONE_NAME_PER_OWNER)
}

fn violates(error: &sqlx::Error, constraint: &str) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.constraint())
        == Some(constraint)
}

pub(crate) async fn active_run_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT name FROM finetune_runs
         WHERE owner_id = $1 AND booking_id IS NULL AND engine = 'standard'
           AND state IN ('waiting', 'starting', 'running')",
        owner,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn waiting_runs(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<WaitingRun>, sqlx::Error> {
    sqlx::query_as!(
        WaitingRun,
        r#"SELECT id AS "id: RunId", owner_id, base_model, dataset, lora_rank, epochs,
                  micro_batch AS "micro_batch!", seq_len AS "seq_len!",
                  reserved_mib AS "reserved_mib!", started_at
           FROM finetune_runs WHERE booking_id IS NULL AND state = 'waiting'
           ORDER BY started_at, id"#,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn live_class_runs(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<TrackedRun>, sqlx::Error> {
    sqlx::query_as!(
        TrackedRun,
        r#"SELECT id AS "id: RunId", owner_id, booking_id, namespace, state AS "state: RunState",
                  engine AS "engine: Engine", template AS "template: Template", started_at
           FROM finetune_runs
           WHERE booking_id IS NULL AND engine = 'standard' AND state IN ('starting', 'running')"#,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn admitted_runs(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<AdmittedRun>, sqlx::Error> {
    sqlx::query_as!(
        AdmittedRun,
        r#"SELECT class_slice AS "class_slice!", reserved_mib AS "reserved_mib!",
                  admitted_at AS "admitted_at!", time_limit_minutes AS "time_limit_minutes!"
           FROM finetune_runs
           WHERE booking_id IS NULL AND engine = 'standard' AND state IN ('starting', 'running')"#,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn admit(
    executor: impl PgExecutor<'_>,
    admission: &Admission<'_>,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query!(
        "UPDATE finetune_runs
         SET state = 'starting', class_slice = $2, time_limit_minutes = $3, job_spec = $4,
             admitted_at = $5, updated_at = $5
         WHERE id = $1 AND state = 'waiting'",
        admission.id.as_uuid(),
        admission.slice,
        admission.minutes,
        Json(admission.job_spec) as _,
        admission.at,
    )
    .execute(executor)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub(crate) async fn spans_since(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    since: OffsetDateTime,
) -> Result<Vec<(OffsetDateTime, Option<OffsetDateTime>)>, sqlx::Error> {
    Ok(sqlx::query!(
        r#"SELECT admitted_at AS "admitted_at!", finished_at FROM finetune_runs
           WHERE owner_id = $1 AND booking_id IS NULL AND admitted_at IS NOT NULL
             AND (finished_at IS NULL OR finished_at > $2)"#,
        owner,
        since,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(|span| (span.admitted_at, span.finished_at))
    .collect())
}

pub(crate) async fn record_report(
    executor: impl PgExecutor<'_>,
    run: RunId,
    report: &serde_json::Value,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE finetune_runs SET report = $2 WHERE id = $1",
        run.as_uuid(),
        report,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn insert_dataset(
    executor: impl PgExecutor<'_>,
    dataset: &NewDataset<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO finetune_datasets (id, owner_id, name, content, examples, bytes, created_at,
                                        updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
        dataset.id,
        dataset.owner,
        dataset.name,
        dataset.content,
        dataset.examples,
        dataset.bytes,
        dataset.at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn keep_library_copy(
    executor: impl PgExecutor<'_>,
    dataset: &NewDataset<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO finetune_datasets (id, owner_id, name, content, examples, bytes, created_at,
                                        updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
         ON CONFLICT (owner_id, name) DO UPDATE
         SET content = EXCLUDED.content, examples = EXCLUDED.examples, bytes = EXCLUDED.bytes,
             updated_at = EXCLUDED.updated_at",
        dataset.id,
        dataset.owner,
        dataset.name,
        dataset.content,
        dataset.examples,
        dataset.bytes,
        dataset.at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn datasets_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<DatasetSummary>, sqlx::Error> {
    sqlx::query_as!(
        DatasetSummary,
        "SELECT id, name, examples, bytes, created_at FROM finetune_datasets
         WHERE owner_id = $1 ORDER BY created_at DESC, id DESC",
        owner,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn dataset_name(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT name FROM finetune_datasets WHERE owner_id = $1 AND id = $2",
        owner,
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn dataset_content(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    name: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT content FROM finetune_datasets WHERE owner_id = $1 AND name = $2",
        owner,
        name,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn insert_window(
    executor: impl PgExecutor<'_>,
    window: &WindowRow,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO finetune_lab_windows (id, batch_id, opened_by, starts_at, ends_at)
         VALUES ($1, $2, $3, $4, $5)",
        window.id,
        window.batch_id,
        window.opened_by,
        window.starts_at,
        window.ends_at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn windows_ending_after(
    executor: impl PgExecutor<'_>,
    now: OffsetDateTime,
) -> Result<Vec<WindowRow>, sqlx::Error> {
    sqlx::query_as!(
        WindowRow,
        "SELECT id, batch_id, opened_by, starts_at, ends_at FROM finetune_lab_windows
         WHERE ends_at > $1 ORDER BY ends_at, id",
        now,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn window(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<WindowRow>, sqlx::Error> {
    sqlx::query_as!(
        WindowRow,
        "SELECT id, batch_id, opened_by, starts_at, ends_at FROM finetune_lab_windows
         WHERE id = $1",
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn close_window(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query!(
        "UPDATE finetune_lab_windows SET ends_at = $2, updated_at = $2
         WHERE id = $1 AND starts_at < $2 AND ends_at > $2",
        id,
        now,
    )
    .execute(executor)
    .await?;
    Ok(updated.rows_affected() == 1)
}
