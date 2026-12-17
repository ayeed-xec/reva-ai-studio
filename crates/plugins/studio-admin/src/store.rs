use sqlx::PgExecutor;
use studio_ports::inference::ModelId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::backups::{BackupRun, Outcome};
use crate::settings::{PlatformSettings, SettingsForm};
use crate::switch::{Note, RouterTier, SwitchRequest, SwitchState};

pub(crate) struct StoredSettings {
    pub(crate) form: SettingsForm,
    pub(crate) updated_by: Uuid,
    pub(crate) updated_at: OffsetDateTime,
}

pub(crate) struct SwitchRow {
    pub(crate) id: Uuid,
    pub(crate) tier: RouterTier,
    pub(crate) current_model: Option<String>,
    pub(crate) requested_model: String,
    pub(crate) reason: String,
    pub(crate) state: SwitchState,
    pub(crate) requested_by: Uuid,
    pub(crate) resolved_by: Option<Uuid>,
    pub(crate) resolution_note: Option<String>,
    pub(crate) resolved_at: Option<OffsetDateTime>,
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) struct Resolution<'a> {
    pub(crate) state: SwitchState,
    pub(crate) by: Uuid,
    pub(crate) note: &'a Note,
    pub(crate) at: OffsetDateTime,
}

pub(crate) async fn settings(
    executor: impl PgExecutor<'_>,
) -> Result<Option<StoredSettings>, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT student_in_flight_requests, student_max_input_tokens, student_max_output_tokens,
                class_group_size, notebook_cpu_cores, notebook_memory_gib, students_train_on_gpu,
                admin_contact, updated_by, updated_at
         FROM admin_settings WHERE singleton"
    )
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| StoredSettings {
        form: SettingsForm {
            student_in_flight_requests: i64::from(row.student_in_flight_requests),
            student_max_input_tokens: i64::from(row.student_max_input_tokens),
            student_max_output_tokens: i64::from(row.student_max_output_tokens),
            class_group_size: i64::from(row.class_group_size),
            notebook_cpu_cores: i64::from(row.notebook_cpu_cores),
            notebook_memory_gib: i64::from(row.notebook_memory_gib),
            students_train_on_gpu: row.students_train_on_gpu,
            admin_contact: row.admin_contact,
        },
        updated_by: row.updated_by,
        updated_at: row.updated_at,
    }))
}

pub(crate) async fn save_settings(
    executor: impl PgExecutor<'_>,
    settings: &PlatformSettings,
    by: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO admin_settings (
             student_in_flight_requests, student_max_input_tokens, student_max_output_tokens,
             class_group_size, notebook_cpu_cores, notebook_memory_gib, students_train_on_gpu,
             admin_contact, updated_by, created_at, updated_at
         )
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)
         ON CONFLICT (singleton) DO UPDATE SET
             student_in_flight_requests = EXCLUDED.student_in_flight_requests,
             student_max_input_tokens = EXCLUDED.student_max_input_tokens,
             student_max_output_tokens = EXCLUDED.student_max_output_tokens,
             class_group_size = EXCLUDED.class_group_size,
             notebook_cpu_cores = EXCLUDED.notebook_cpu_cores,
             notebook_memory_gib = EXCLUDED.notebook_memory_gib,
             students_train_on_gpu = EXCLUDED.students_train_on_gpu,
             admin_contact = EXCLUDED.admin_contact,
             updated_by = EXCLUDED.updated_by,
             updated_at = EXCLUDED.updated_at",
        i32::from(settings.student_in_flight_requests.get()),
        i32::from(settings.student_max_input_tokens.get()),
        i32::from(settings.student_max_output_tokens.get()),
        i32::from(settings.class_group_size.get()),
        i32::from(settings.notebook_cpu_cores.get()),
        i32::from(settings.notebook_memory_gib.get()),
        settings.students_train_on_gpu,
        settings.admin_contact,
        by,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn insert_switch(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    request: &SwitchRequest,
    by: Uuid,
    at: OffsetDateTime,
) -> Result<SwitchRow, sqlx::Error> {
    sqlx::query_as!(
        SwitchRow,
        r#"INSERT INTO admin_model_switches
               (id, tier, current_model, requested_model, reason, state, requested_by, created_at, updated_at)
           VALUES ($1, $2, $3, $4, $5, 'requested', $6, $7, $7)
           RETURNING id, tier AS "tier: RouterTier", current_model, requested_model, reason,
                     state AS "state: SwitchState", requested_by, resolved_by, resolution_note,
                     resolved_at, created_at"#,
        id,
        request.tier as RouterTier,
        request.current.as_ref().map(ModelId::as_str),
        request.requested.as_str(),
        request.reason.as_str(),
        by,
        at,
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn switches(
    executor: impl PgExecutor<'_>,
    limit: i64,
) -> Result<Vec<SwitchRow>, sqlx::Error> {
    sqlx::query_as!(
        SwitchRow,
        r#"SELECT id, tier AS "tier: RouterTier", current_model, requested_model, reason,
                  state AS "state: SwitchState", requested_by, resolved_by, resolution_note,
                  resolved_at, created_at
           FROM admin_model_switches
           ORDER BY created_at DESC, id DESC
           LIMIT $1"#,
        limit,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn switch_for_update(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<SwitchRow>, sqlx::Error> {
    sqlx::query_as!(
        SwitchRow,
        r#"SELECT id, tier AS "tier: RouterTier", current_model, requested_model, reason,
                  state AS "state: SwitchState", requested_by, resolved_by, resolution_note,
                  resolved_at, created_at
           FROM admin_model_switches
           WHERE id = $1
           FOR UPDATE"#,
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn resolve_switch(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    resolution: &Resolution<'_>,
) -> Result<SwitchRow, sqlx::Error> {
    sqlx::query_as!(
        SwitchRow,
        r#"UPDATE admin_model_switches
           SET state = $2, resolved_by = $3, resolution_note = $4, resolved_at = $5, updated_at = $5
           WHERE id = $1
           RETURNING id, tier AS "tier: RouterTier", current_model, requested_model, reason,
                     state AS "state: SwitchState", requested_by, resolved_by, resolution_note,
                     resolved_at, created_at"#,
        id,
        resolution.state as SwitchState,
        resolution.by,
        resolution.note.as_str(),
        resolution.at,
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn backup_runs(
    executor: impl PgExecutor<'_>,
    limit: i64,
) -> Result<Vec<BackupRun>, sqlx::Error> {
    sqlx::query_as!(
        BackupRun,
        r#"SELECT id, started_at, finished_at, outcome AS "outcome: Outcome", archive_name,
                  size_bytes, table_count, file_count, error,
                  archive_removed_at IS NOT NULL AS "archive_removed!",
                  copy_outcome AS "copy: Outcome", copy_error
           FROM admin_backup_runs
           ORDER BY finished_at DESC, id DESC
           LIMIT $1"#,
        limit,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn last_successful_backup(
    executor: impl PgExecutor<'_>,
) -> Result<Option<BackupRun>, sqlx::Error> {
    sqlx::query_as!(
        BackupRun,
        r#"SELECT id, started_at, finished_at, outcome AS "outcome: Outcome", archive_name,
                  size_bytes, table_count, file_count, error,
                  archive_removed_at IS NOT NULL AS "archive_removed!",
                  copy_outcome AS "copy: Outcome", copy_error
           FROM admin_backup_runs
           WHERE outcome = 'succeeded'
           ORDER BY finished_at DESC, id DESC
           LIMIT 1"#,
    )
    .fetch_optional(executor)
    .await
}
