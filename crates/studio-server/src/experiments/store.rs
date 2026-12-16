use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(crate) struct BriefRow {
    pub(crate) title: String,
    pub(crate) aim: String,
    pub(crate) instructions: String,
    pub(crate) required_names: sqlx::types::Json<Vec<String>>,
    pub(crate) ai_help: String,
    pub(crate) batches: Vec<Uuid>,
}

pub(crate) async fn brief(pool: &PgPool, id: Uuid) -> Result<Option<BriefRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT e.title, e.aim, e.instructions, e.required_names, e.ai_help::text AS ai_help, \
         COALESCE(ARRAY(SELECT a.cohort_id FROM labs_assignments a \
             WHERE a.lab_id = e.lab_id AND a.version = e.lab_version), '{}') AS batches \
         FROM labs_experiments e WHERE e.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub(crate) async fn of_batch(
    pool: &PgPool,
    batch: Uuid,
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT e.id, e.title FROM labs_experiments e \
         JOIN labs_assignments a ON a.lab_id = e.lab_id AND a.version = e.lab_version \
         WHERE a.cohort_id = $1 ORDER BY e.lab_id, e.position",
    )
    .bind(batch)
    .fetch_all(pool)
    .await
}

pub(crate) async fn planner_settings(pool: &PgPool) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar("SELECT value FROM studio_settings WHERE name = 'planner'")
        .fetch_optional(pool)
        .await
}

pub(crate) async fn in_notebook_of(
    pool: &PgPool,
    student: Uuid,
    lab: Option<Uuid>,
    experiment: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM notebooks_sections s \
         JOIN notebooks_lab_notebooks n ON n.id = s.notebook_id \
         WHERE n.user_id = $1 AND s.experiment_id = $2 \
         AND ($3::uuid IS NULL OR n.lab_id = $3))",
    )
    .bind(student)
    .bind(experiment)
    .bind(lab)
    .fetch_one(pool)
    .await
}
