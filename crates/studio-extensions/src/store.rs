use serde_json::Value;
use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{Call, Installation, InstallationState};
use crate::error::ExtensionError;

struct InstallationRow {
    id: Uuid,
    manifest: Value,
    state: InstallationState,
    approved_permissions: Vec<String>,
    failed_polls: i32,
    polled_at: Option<OffsetDateTime>,
    installed_at: OffsetDateTime,
    approved_at: Option<OffsetDateTime>,
}

impl TryFrom<InstallationRow> for Installation {
    type Error = ExtensionError;

    fn try_from(row: InstallationRow) -> Result<Self, ExtensionError> {
        Ok(Self {
            id: row.id,
            manifest: serde_json::from_value(row.manifest)?,
            state: row.state,
            approved: row.approved_permissions,
            failed_polls: u32::try_from(row.failed_polls).unwrap_or_default(),
            polled_at: row.polled_at,
            installed_at: row.installed_at,
            approved_at: row.approved_at,
        })
    }
}

pub struct ClaimedDelivery {
    pub id: Uuid,
    pub installation_id: Uuid,
    pub base_url: String,
    pub path: String,
    pub body: String,
    pub created_at: OffsetDateTime,
    pub attempts: i32,
}

pub struct StoredValue {
    pub value: Value,
    pub updated_at: OffsetDateTime,
}

pub struct Person {
    pub id: Uuid,
    pub display_name: String,
    pub email: Option<String>,
    pub persona: String,
}

pub async fn insert_installation(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    extension_id: &str,
    manifest: &Value,
    installed_by: Uuid,
    at: OffsetDateTime,
) -> Result<bool, ExtensionError> {
    let inserted = sqlx::query!(
        "INSERT INTO extension_installations
             (id, extension_id, manifest, state, installed_by, installed_at, updated_at)
         VALUES ($1, $2, $3, 'waiting_for_approval', $4, $5, $5)
         ON CONFLICT (extension_id) DO NOTHING",
        id,
        extension_id,
        manifest,
        installed_by,
        at,
    )
    .execute(executor)
    .await?;
    Ok(inserted.rows_affected() == 1)
}

pub async fn installations(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<Installation>, ExtensionError> {
    sqlx::query_as!(
        InstallationRow,
        r#"SELECT id, manifest, state AS "state: InstallationState", approved_permissions,
                  failed_polls, polled_at, installed_at, approved_at
           FROM extension_installations ORDER BY installed_at, extension_id"#,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(Installation::try_from)
    .collect()
}

pub async fn installation(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<Installation>, ExtensionError> {
    sqlx::query_as!(
        InstallationRow,
        r#"SELECT id, manifest, state AS "state: InstallationState", approved_permissions,
                  failed_polls, polled_at, installed_at, approved_at
           FROM extension_installations WHERE id = $1"#,
        id,
    )
    .fetch_optional(executor)
    .await?
    .map(Installation::try_from)
    .transpose()
}

pub async fn installation_for(
    executor: impl PgExecutor<'_>,
    extension_id: &str,
) -> Result<Option<Installation>, ExtensionError> {
    sqlx::query_as!(
        InstallationRow,
        r#"SELECT id, manifest, state AS "state: InstallationState", approved_permissions,
                  failed_polls, polled_at, installed_at, approved_at
           FROM extension_installations WHERE extension_id = $1"#,
        extension_id,
    )
    .fetch_optional(executor)
    .await?
    .map(Installation::try_from)
    .transpose()
}

pub async fn installation_with_token(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
) -> Result<Option<Installation>, ExtensionError> {
    sqlx::query_as!(
        InstallationRow,
        r#"SELECT id, manifest, state AS "state: InstallationState", approved_permissions,
                  failed_polls, polled_at, installed_at, approved_at
           FROM extension_installations WHERE token_hash = $1 AND state = 'on'"#,
        token_hash,
    )
    .fetch_optional(executor)
    .await?
    .map(Installation::try_from)
    .transpose()
}

pub async fn subscribers(
    executor: impl PgExecutor<'_>,
    event_type: &str,
) -> Result<Vec<Installation>, ExtensionError> {
    sqlx::query_as!(
        InstallationRow,
        r#"SELECT id, manifest, state AS "state: InstallationState", approved_permissions,
                  failed_polls, polled_at, installed_at, approved_at
           FROM extension_installations
           WHERE state = 'on'
             AND manifest->'events' @> jsonb_build_array(jsonb_build_object('event', $1::text))"#,
        event_type,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(Installation::try_from)
    .collect()
}

pub async fn approve(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    permissions: &[String],
    token_hash: &[u8],
    approved_by: Uuid,
    at: OffsetDateTime,
) -> Result<bool, ExtensionError> {
    let approved = sqlx::query!(
        "UPDATE extension_installations
         SET state = 'on', approved_permissions = $2, token_hash = $3, approved_by = $4,
             approved_at = $5, updated_at = $5
         WHERE id = $1 AND state = 'waiting_for_approval'",
        id,
        permissions,
        token_hash,
        approved_by,
        at,
    )
    .execute(executor)
    .await?;
    Ok(approved.rows_affected() == 1)
}

pub async fn switch(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    state: InstallationState,
    at: OffsetDateTime,
) -> Result<bool, ExtensionError> {
    let switched = sqlx::query!(
        "UPDATE extension_installations SET state = $2, updated_at = $3
         WHERE id = $1 AND state <> 'waiting_for_approval'",
        id,
        state as InstallationState,
        at,
    )
    .execute(executor)
    .await?;
    Ok(switched.rows_affected() == 1)
}

pub async fn remove(executor: impl PgExecutor<'_>, id: Uuid) -> Result<bool, ExtensionError> {
    let removed = sqlx::query!("DELETE FROM extension_installations WHERE id = $1", id)
        .execute(executor)
        .await?;
    Ok(removed.rows_affected() == 1)
}

pub async fn record_poll(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    responded: bool,
    at: OffsetDateTime,
) -> Result<(), ExtensionError> {
    sqlx::query!(
        "UPDATE extension_installations
         SET failed_polls = CASE WHEN $2 THEN 0 ELSE failed_polls + 1 END, polled_at = $3
         WHERE id = $1",
        id,
        responded,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn record_failed_call(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<(), ExtensionError> {
    sqlx::query!(
        "UPDATE extension_installations SET failed_polls = failed_polls + 1 WHERE id = $1",
        id,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn value(
    executor: impl PgExecutor<'_>,
    installation: Uuid,
    key: &str,
) -> Result<Option<StoredValue>, ExtensionError> {
    Ok(sqlx::query_as!(
        StoredValue,
        "SELECT value, updated_at FROM extension_values WHERE installation_id = $1 AND key = $2",
        installation,
        key,
    )
    .fetch_optional(executor)
    .await?)
}

pub async fn put_value(
    executor: impl PgExecutor<'_>,
    installation: Uuid,
    key: &str,
    value: &Value,
    at: OffsetDateTime,
) -> Result<(), ExtensionError> {
    sqlx::query!(
        "INSERT INTO extension_values (installation_id, key, value, updated_at)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (installation_id, key) DO UPDATE SET value = $3, updated_at = $4",
        installation,
        key,
        value,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn delete_value(
    executor: impl PgExecutor<'_>,
    installation: Uuid,
    key: &str,
) -> Result<(), ExtensionError> {
    sqlx::query!(
        "DELETE FROM extension_values WHERE installation_id = $1 AND key = $2",
        installation,
        key,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn insert_delivery(
    executor: impl PgExecutor<'_>,
    installation: Uuid,
    event_id: Uuid,
    path: &str,
    body: &str,
    at: OffsetDateTime,
) -> Result<(), ExtensionError> {
    sqlx::query!(
        "INSERT INTO extension_deliveries
             (id, installation_id, event_id, path, body, next_attempt_at, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $6)
         ON CONFLICT (installation_id, event_id) DO NOTHING",
        Uuid::now_v7(),
        installation,
        event_id,
        path,
        body,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn claim_deliveries(
    executor: impl PgExecutor<'_>,
    now: OffsetDateTime,
    lease_until: OffsetDateTime,
    limit: i64,
) -> Result<Vec<ClaimedDelivery>, ExtensionError> {
    Ok(sqlx::query_as!(
        ClaimedDelivery,
        r#"UPDATE extension_deliveries d
           SET attempts = d.attempts + 1, locked_until = $2
           FROM extension_installations i
           WHERE i.id = d.installation_id
             AND d.id IN (
                 SELECT due.id FROM extension_deliveries due
                 JOIN extension_installations owner ON owner.id = due.installation_id
                 WHERE due.delivered_at IS NULL AND due.abandoned_at IS NULL
                   AND due.next_attempt_at <= $1
                   AND (due.locked_until IS NULL OR due.locked_until <= $1)
                   AND owner.state = 'on' AND owner.failed_polls < 3
                 ORDER BY due.next_attempt_at
                 LIMIT $3
                 FOR UPDATE OF due SKIP LOCKED
             )
           RETURNING d.id, d.installation_id, i.manifest->>'base_url' AS "base_url!", d.path,
                     d.body, d.created_at, d.attempts"#,
        now,
        lease_until,
        limit,
    )
    .fetch_all(executor)
    .await?)
}

pub async fn finish_delivery(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    status: Option<i16>,
    delivered_at: Option<OffsetDateTime>,
    next_attempt_at: Option<OffsetDateTime>,
    abandoned_at: Option<OffsetDateTime>,
) -> Result<(), ExtensionError> {
    sqlx::query!(
        "UPDATE extension_deliveries
         SET last_status = $2, delivered_at = $3,
             next_attempt_at = COALESCE($4, next_attempt_at), abandoned_at = $5,
             locked_until = NULL
         WHERE id = $1",
        id,
        status,
        delivered_at,
        next_attempt_at,
        abandoned_at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn ran_through(
    executor: impl PgExecutor<'_>,
    installation: Uuid,
    name: &str,
) -> Result<Option<OffsetDateTime>, ExtensionError> {
    Ok(sqlx::query_scalar!(
        "SELECT ran_through FROM extension_schedule_runs WHERE installation_id = $1 AND name = $2",
        installation,
        name,
    )
    .fetch_optional(executor)
    .await?)
}

pub async fn set_ran_through(
    executor: impl PgExecutor<'_>,
    installation: Uuid,
    name: &str,
    at: OffsetDateTime,
) -> Result<(), ExtensionError> {
    sqlx::query!(
        "INSERT INTO extension_schedule_runs (installation_id, name, ran_through)
         VALUES ($1, $2, $3)
         ON CONFLICT (installation_id, name) DO UPDATE SET ran_through = $3",
        installation,
        name,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn person(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<Person>, ExtensionError> {
    Ok(sqlx::query_as!(
        Person,
        r#"SELECT users.id, users.display_name, users.email,
                  COALESCE((SELECT roles.key
                            FROM role_assignments JOIN roles ON roles.id = role_assignments.role_id
                            WHERE role_assignments.user_id = users.id
                              AND role_assignments.scope = 'global'
                              AND roles.key IN ('admin', 'faculty', 'researcher', 'student')
                            ORDER BY array_position(ARRAY['admin', 'faculty', 'researcher', 'student'], roles.key)
                            LIMIT 1), 'student') AS "persona!"
           FROM users WHERE users.id = $1"#,
        id,
    )
    .fetch_optional(executor)
    .await?)
}

pub async fn recent_calls(
    executor: impl PgExecutor<'_>,
    label: &str,
    limit: i64,
) -> Result<Vec<Call>, ExtensionError> {
    let rows = sqlx::query!(
        "SELECT created_at, method, path, status, actor_id FROM audit_events
         WHERE plugin = $1 ORDER BY created_at DESC, id DESC LIMIT $2",
        label,
        limit,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Call {
            at: row.created_at,
            method: row.method,
            path: row.path,
            status: row.status.and_then(|status| u16::try_from(status).ok()),
            actor_id: row.actor_id,
        })
        .collect())
}
