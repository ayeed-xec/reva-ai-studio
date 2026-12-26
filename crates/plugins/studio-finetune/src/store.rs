use serde::Serialize;
use serde_json::Value;
use sqlx::PgExecutor;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{ArtefactKind, Change, Engine, Metric, RunState};
use crate::run::RunId;
use crate::template::Template;

const ONE_LIVE_RUN_PER_BOOKING: &str = "finetune_runs_one_live_per_booking_idx";
const ONE_RUN_PER_OFFLOAD_SLOT: &str = "finetune_runs_one_run_per_offload_slot_idx";

pub(crate) struct NewRun<'a> {
    pub(crate) id: RunId,
    pub(crate) owner: Uuid,
    pub(crate) booking: Option<Uuid>,
    pub(crate) engine: Engine,
    pub(crate) offload_claim: Option<&'a str>,
    pub(crate) name: &'a str,
    pub(crate) template: Template,
    pub(crate) base_model: &'a str,
    pub(crate) dataset: &'a str,
    pub(crate) lora_rank: i32,
    pub(crate) epochs: i32,
    pub(crate) namespace: &'a str,
    pub(crate) job_spec: &'a Value,
    pub(crate) started_at: OffsetDateTime,
    pub(crate) continued_from: Option<RunId>,
}

pub(crate) struct TrackedRun {
    pub(crate) id: RunId,
    pub(crate) owner_id: Uuid,
    pub(crate) booking_id: Option<Uuid>,
    pub(crate) namespace: String,
    pub(crate) state: RunState,
    pub(crate) engine: Engine,
    pub(crate) template: Template,
    pub(crate) started_at: OffsetDateTime,
}

impl TrackedRun {
    pub(crate) fn is_class(&self) -> bool {
        self.engine == Engine::Standard && self.booking_id.is_none()
    }
}

#[derive(Serialize)]
pub(crate) struct RunSummary {
    pub(crate) id: RunId,
    pub(crate) name: String,
    pub(crate) template: Template,
    pub(crate) engine: Engine,
    pub(crate) base_model: String,
    pub(crate) state: RunState,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) finished_at: Option<OffsetDateTime>,
    pub(crate) continued_from: Option<RunId>,
    pub(crate) continued_from_name: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct ContinuableRun {
    pub(crate) id: RunId,
    pub(crate) name: String,
    pub(crate) template: Template,
    pub(crate) base_model: String,
    pub(crate) lora_rank: i32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) finished_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
pub(crate) struct RunRecord {
    pub(crate) id: RunId,
    pub(crate) booking_id: Option<Uuid>,
    pub(crate) name: String,
    pub(crate) template: Template,
    pub(crate) base_model: String,
    pub(crate) dataset: String,
    pub(crate) lora_rank: i32,
    pub(crate) epochs: i32,
    pub(crate) namespace: String,
    pub(crate) job_spec: Option<Value>,
    pub(crate) state: RunState,
    pub(crate) outcome: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) finished_at: Option<OffsetDateTime>,
    pub(crate) reserved_mib: Option<i32>,
    pub(crate) micro_batch: Option<i32>,
    pub(crate) seq_len: Option<i32>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) admitted_at: Option<OffsetDateTime>,
    pub(crate) time_limit_minutes: Option<i32>,
    pub(crate) report: Option<Value>,
    pub(crate) engine: Engine,
    pub(crate) offload_claim: Option<String>,
    pub(crate) continued_from: Option<RunId>,
    pub(crate) continued_from_name: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct MetricSample {
    pub(crate) metric: Metric,
    pub(crate) value: f64,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) recorded_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct Artefact {
    pub(crate) kind: ArtefactKind,
    pub(crate) location: String,
}

pub(crate) async fn insert_run(
    executor: impl PgExecutor<'_>,
    run: &NewRun<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO finetune_runs (id, owner_id, booking_id, name, template, base_model, dataset,
                                    lora_rank, epochs, namespace, job_spec, state, started_at,
                                    engine, offload_claim, continued_from)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'starting', $12, $13, $14, $15)",
        run.id.as_uuid(),
        run.owner,
        run.booking,
        run.name,
        run.template as Template,
        run.base_model,
        run.dataset,
        run.lora_rank,
        run.epochs,
        run.namespace,
        Json(run.job_spec) as _,
        run.started_at,
        run.engine as Engine,
        run.offload_claim,
        run.continued_from.map(RunId::as_uuid),
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn live_run_in_booking(
    executor: impl PgExecutor<'_>,
    booking: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT name FROM finetune_runs
         WHERE booking_id = $1 AND state IN ('starting', 'running')",
        booking,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) fn is_second_live_run(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.constraint())
        == Some(ONE_LIVE_RUN_PER_BOOKING)
}

pub(crate) fn is_slot_taken(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.constraint())
        == Some(ONE_RUN_PER_OFFLOAD_SLOT)
}

pub(crate) async fn runs_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<RunSummary>, sqlx::Error> {
    sqlx::query_as!(
        RunSummary,
        r#"SELECT run.id AS "id: RunId", run.name, run.template AS "template: Template",
                  run.engine AS "engine: Engine", run.base_model,
                  run.state AS "state: RunState", run.started_at, run.finished_at,
                  run.continued_from AS "continued_from: RunId",
                  earlier.name AS "continued_from_name?"
           FROM finetune_runs run
           LEFT JOIN finetune_runs earlier
                  ON earlier.id = run.continued_from AND earlier.owner_id = run.owner_id
           WHERE run.owner_id = $1
           ORDER BY run.started_at DESC, run.id DESC"#,
        owner,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn continuable_runs_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<ContinuableRun>, sqlx::Error> {
    sqlx::query_as!(
        ContinuableRun,
        r#"SELECT id AS "id: RunId", name, template AS "template: Template", base_model,
                  lora_rank, finished_at
           FROM finetune_runs
           WHERE owner_id = $1 AND state = 'succeeded' AND engine = 'standard'
                 AND template IN ('lora', 'qlora')
           ORDER BY finished_at DESC, id DESC"#,
        owner,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn live_runs_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<TrackedRun>, sqlx::Error> {
    sqlx::query_as!(
        TrackedRun,
        r#"SELECT id AS "id: RunId", owner_id, booking_id, namespace, state AS "state: RunState",
                  engine AS "engine: Engine", template AS "template: Template", started_at
           FROM finetune_runs WHERE owner_id = $1 AND state IN ('waiting', 'starting', 'running')"#,
        owner,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn tracked_run(
    executor: impl PgExecutor<'_>,
    id: RunId,
    owner: Uuid,
) -> Result<Option<TrackedRun>, sqlx::Error> {
    sqlx::query_as!(
        TrackedRun,
        r#"SELECT id AS "id: RunId", owner_id, booking_id, namespace, state AS "state: RunState",
                  engine AS "engine: Engine", template AS "template: Template", started_at
           FROM finetune_runs WHERE id = $1 AND owner_id = $2"#,
        id.as_uuid(),
        owner,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn run_of(
    executor: impl PgExecutor<'_>,
    id: RunId,
    owner: Uuid,
) -> Result<Option<RunRecord>, sqlx::Error> {
    sqlx::query_as!(
        RunRecord,
        r#"SELECT run.id AS "id: RunId", run.booking_id, run.name,
                  run.template AS "template: Template", run.base_model, run.dataset,
                  run.lora_rank, run.epochs, run.namespace, run.job_spec,
                  run.state AS "state: RunState", run.outcome, run.started_at, run.finished_at,
                  run.reserved_mib, run.micro_batch, run.seq_len, run.admitted_at,
                  run.time_limit_minutes, run.report, run.engine AS "engine: Engine",
                  run.offload_claim, run.continued_from AS "continued_from: RunId",
                  earlier.name AS "continued_from_name?"
           FROM finetune_runs run
           LEFT JOIN finetune_runs earlier
                  ON earlier.id = run.continued_from AND earlier.owner_id = run.owner_id
           WHERE run.id = $1 AND run.owner_id = $2"#,
        id.as_uuid(),
        owner,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn transition(
    executor: impl PgExecutor<'_>,
    id: RunId,
    from: RunState,
    change: &Change,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let finished_at = (!change.state.is_live()).then_some(now);
    let updated = sqlx::query!(
        "UPDATE finetune_runs SET state = $3, outcome = $4, finished_at = $5, updated_at = $6
         WHERE id = $1 AND state = $2",
        id.as_uuid(),
        from as RunState,
        change.state as RunState,
        change.outcome,
        finished_at,
        now,
    )
    .execute(executor)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub(crate) async fn insert_artefact(
    executor: impl PgExecutor<'_>,
    run: RunId,
    kind: ArtefactKind,
    location: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO finetune_run_artefacts (id, run_id, kind, location) VALUES ($1, $2, $3, $4)
         ON CONFLICT (run_id, kind) DO NOTHING",
        Uuid::now_v7(),
        run.as_uuid(),
        kind as ArtefactKind,
        location,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn insert_metric(
    executor: impl PgExecutor<'_>,
    run: RunId,
    metric: Metric,
    value: f64,
    recorded_at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO finetune_run_metrics (id, run_id, metric, value, recorded_at)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (run_id, metric, recorded_at) DO NOTHING",
        Uuid::now_v7(),
        run.as_uuid(),
        metric as Metric,
        value,
        recorded_at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn metrics_of(
    executor: impl PgExecutor<'_>,
    run: RunId,
) -> Result<Vec<MetricSample>, sqlx::Error> {
    sqlx::query_as!(
        MetricSample,
        r#"SELECT metric AS "metric: Metric", value, recorded_at FROM finetune_run_metrics
           WHERE run_id = $1 ORDER BY recorded_at DESC, metric LIMIT 240"#,
        run.as_uuid(),
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn artefacts_of(
    executor: impl PgExecutor<'_>,
    run: RunId,
) -> Result<Vec<Artefact>, sqlx::Error> {
    sqlx::query_as!(
        Artefact,
        r#"SELECT kind AS "kind: ArtefactKind", location FROM finetune_run_artefacts
           WHERE run_id = $1 ORDER BY kind"#,
        run.as_uuid(),
    )
    .fetch_all(executor)
    .await
}
