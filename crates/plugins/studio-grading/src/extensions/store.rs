use sqlx::{PgExecutor, PgTransaction};
use studio_db::DbError;
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::AssignmentId;

pub struct Extension {
    pub assignment: AssignmentId,
    pub student: UserId,
    pub due_at: OffsetDateTime,
    pub reason: String,
    pub granted_by: UserId,
}

struct ExtensionRow {
    assignment: AssignmentId,
    student_id: Uuid,
    due_at: OffsetDateTime,
    reason: String,
    granted_by: Uuid,
}

pub async fn save(
    transaction: &mut PgTransaction<'_>,
    extension: &Extension,
    at: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO grading_extensions
             (assignment_id, student_id, due_at, reason, granted_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $6)
         ON CONFLICT (assignment_id, student_id) DO UPDATE
         SET due_at = $3, reason = $4, granted_by = $5, updated_at = $6",
        extension.assignment as AssignmentId,
        extension.student.as_uuid(),
        extension.due_at,
        extension.reason,
        extension.granted_by.as_uuid(),
        at,
    )
    .execute(&mut **transaction)
    .await?;
    sqlx::query!(
        "UPDATE grading_submissions SET late = created_at > $3, updated_at = $4
         WHERE assignment_id = $1 AND student_id = $2",
        extension.assignment as AssignmentId,
        extension.student.as_uuid(),
        extension.due_at,
        at,
    )
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn of_assignment(
    executor: impl PgExecutor<'_>,
    assignment: AssignmentId,
) -> Result<Vec<Extension>, DbError> {
    Ok(sqlx::query_as!(
        ExtensionRow,
        r#"SELECT assignment_id AS "assignment: AssignmentId", student_id, due_at, reason, granted_by
           FROM grading_extensions WHERE assignment_id = $1 ORDER BY due_at, student_id"#,
        assignment as AssignmentId,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(Extension::from)
    .collect())
}

pub async fn of_student(
    executor: impl PgExecutor<'_>,
    student: UserId,
) -> Result<Vec<Extension>, DbError> {
    Ok(sqlx::query_as!(
        ExtensionRow,
        r#"SELECT assignment_id AS "assignment: AssignmentId", student_id, due_at, reason, granted_by
           FROM grading_extensions WHERE student_id = $1"#,
        student.as_uuid(),
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(Extension::from)
    .collect())
}

impl From<ExtensionRow> for Extension {
    fn from(row: ExtensionRow) -> Self {
        Self {
            assignment: row.assignment,
            student: UserId::from_uuid(row.student_id),
            due_at: row.due_at,
            reason: row.reason,
            granted_by: UserId::from_uuid(row.granted_by),
        }
    }
}
