use sqlx::{PgPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::Section;
use crate::shelf::LabPlan;

pub(crate) async fn bind(
    pool: &PgPool,
    student: Uuid,
    lab: Uuid,
    plan: &LabPlan,
    sections: &[Section],
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let mut work = pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO notebooks_lab_notebooks (id, user_id, lab_id, lab_version, assignment_id, due_at, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (user_id, lab_id) DO UPDATE SET lab_version = EXCLUDED.lab_version, \
           assignment_id = EXCLUDED.assignment_id, due_at = EXCLUDED.due_at \
         RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(student)
    .bind(lab)
    .bind(plan.version)
    .bind(plan.assignment)
    .bind(plan.due_at)
    .bind(now)
    .fetch_one(&mut *work)
    .await?;
    sqlx::query("DELETE FROM notebooks_sections WHERE notebook_id = $1")
        .bind(id)
        .execute(&mut *work)
        .await?;
    for (position, section) in sections.iter().enumerate() {
        sqlx::query(
            "INSERT INTO notebooks_sections (notebook_id, experiment_id, position, heading, gpu) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(id)
        .bind(section.experiment)
        .bind(i32::try_from(position).unwrap_or(i32::MAX))
        .bind(&section.heading)
        .bind(section.gpu)
        .execute(&mut *work)
        .await?;
    }
    work.commit().await
}

pub(crate) async fn unbind(pool: &PgPool, student: Uuid, lab: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM notebooks_sections WHERE notebook_id IN \
         (SELECT id FROM notebooks_lab_notebooks WHERE user_id = $1 AND lab_id = $2)",
    )
    .bind(student)
    .bind(lab)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn due_at(
    pool: &PgPool,
    student: Uuid,
    lab: Uuid,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT due_at FROM notebooks_lab_notebooks WHERE user_id = $1 AND lab_id = $2",
    )
    .bind(student)
    .bind(lab)
    .fetch_optional(pool)
    .await?;
    row.map(|row| row.try_get::<Option<OffsetDateTime>, _>("due_at"))
        .transpose()
        .map(Option::flatten)
}

pub(crate) async fn on_gpu(pool: &PgPool, student: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM notebooks_gpu_sessions WHERE user_id = $1 AND stopped_at IS NULL)",
    )
    .bind(student)
    .fetch_one(pool)
    .await
}
