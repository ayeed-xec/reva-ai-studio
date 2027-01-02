use serde_json::Value;
use sqlx::types::Json;
use sqlx::{PgExecutor, Row};
use time::OffsetDateTime;

use crate::roles::{HeldRole, RoleKey};
use crate::session::{Grant, Principal};
use crate::user::{UserId, UserSummary};

pub(crate) struct SignInAttempt {
    pub nonce: String,
    pub pkce_verifier: String,
    pub expires_at: OffsetDateTime,
}

pub(crate) struct LocalAccount {
    pub user_id: UserId,
    pub password_hash: String,
    pub disabled: bool,
}

pub(crate) struct UserProfile<'a> {
    pub display_name: &'a str,
    pub email: Option<&'a str>,
}

pub(crate) async fn insert_sign_in_attempt(
    executor: impl PgExecutor<'_>,
    state_hash: &[u8],
    attempt: &SignInAttempt,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO sign_in_attempts (state_hash, nonce, pkce_verifier, expires_at)
         VALUES ($1, $2, $3, $4)",
        state_hash,
        attempt.nonce,
        attempt.pkce_verifier,
        attempt.expires_at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn take_sign_in_attempt(
    executor: impl PgExecutor<'_>,
    state_hash: &[u8],
) -> Result<Option<SignInAttempt>, sqlx::Error> {
    sqlx::query_as!(
        SignInAttempt,
        "DELETE FROM sign_in_attempts WHERE state_hash = $1
         RETURNING nonce, pkce_verifier, expires_at",
        state_hash,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn find_oidc_user(
    executor: impl PgExecutor<'_>,
    issuer: &str,
    subject: &str,
) -> Result<Option<UserId>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT user_id AS "user_id: UserId" FROM oidc_identities
           WHERE issuer = $1 AND subject = $2"#,
        issuer,
        subject,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn insert_user(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
    profile: &UserProfile<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO users (id, display_name, email) VALUES ($1, $2, $3)",
        user_id.as_uuid(),
        profile.display_name,
        profile.email,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn update_user(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
    profile: &UserProfile<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE users SET display_name = $2, email = $3, updated_at = now() WHERE id = $1",
        user_id.as_uuid(),
        profile.display_name,
        profile.email,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn find_added_user(
    executor: impl PgExecutor<'_>,
    email: &str,
) -> Result<Option<UserId>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT users.id AS "id: UserId" FROM users
           WHERE lower(users.email) = lower($1)
             AND NOT EXISTS (SELECT 1 FROM oidc_identities WHERE oidc_identities.user_id = users.id)
             AND NOT EXISTS (SELECT 1 FROM local_accounts WHERE local_accounts.user_id = users.id)
           ORDER BY users.created_at, users.id
           LIMIT 1"#,
        email,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn email_in_use(
    executor: impl PgExecutor<'_>,
    email: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM users WHERE lower(email) = lower($1)) AS "used!""#,
        email,
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn is_disabled(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT disabled_at IS NOT NULL AS "disabled!" FROM users WHERE id = $1"#,
        user_id.as_uuid(),
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn set_disabled(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
    disabled_at: Option<OffsetDateTime>,
) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "UPDATE users SET disabled_at = $2, updated_at = now() WHERE id = $1",
        user_id.as_uuid(),
        disabled_at,
    )
    .execute(executor)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn delete_sessions_of(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM sessions WHERE user_id = $1", user_id.as_uuid())
        .execute(executor)
        .await
        .map(drop)
}

pub(crate) async fn insert_oidc_identity(
    executor: impl PgExecutor<'_>,
    issuer: &str,
    subject: &str,
    user_id: UserId,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO oidc_identities (issuer, subject, user_id) VALUES ($1, $2, $3)",
        issuer,
        subject,
        user_id.as_uuid(),
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn set_password_hash(
    executor: impl PgExecutor<'_>,
    username: &str,
    password_hash: &str,
) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query!(
        "UPDATE local_accounts SET password_hash = $2 WHERE username = $1",
        username,
        password_hash,
    )
    .execute(executor)
    .await?
    .rows_affected();
    Ok(changed > 0)
}

pub(crate) async fn insert_local_account(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
    username: &str,
    password_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO local_accounts (user_id, username, password_hash) VALUES ($1, $2, $3)",
        user_id.as_uuid(),
        username,
        password_hash,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn mark_emergency_account(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE local_accounts SET emergency = true WHERE user_id = $1",
        user_id.as_uuid(),
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn is_emergency_account(
    executor: impl PgExecutor<'_>,
    username: &str,
) -> Result<Option<bool>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT emergency FROM local_accounts WHERE username = $1",
        username,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn find_local_account(
    executor: impl PgExecutor<'_>,
    username: &str,
) -> Result<Option<LocalAccount>, sqlx::Error> {
    sqlx::query_as!(
        LocalAccount,
        r#"SELECT local_accounts.user_id AS "user_id: UserId", local_accounts.password_hash,
                  users.disabled_at IS NOT NULL AS "disabled!"
           FROM local_accounts JOIN users ON users.id = local_accounts.user_id
           WHERE local_accounts.username = $1"#,
        username,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn insert_session(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
    user_id: UserId,
    expires_at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "WITH signed_in AS (UPDATE users SET signed_in_at = $4 WHERE id = $2)
         INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ($1, $2, $3)",
        token_hash,
        user_id.as_uuid(),
        expires_at,
        now,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn record_sign_in(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO auth_sign_ins (user_id, signed_in_at) VALUES ($1, $2)")
        .bind(user_id.as_uuid())
        .bind(now)
        .execute(executor)
        .await
        .map(drop)
}

struct PrincipalRow {
    user_id: UserId,
    display_name: String,
    roles: Vec<String>,
    grants: Json<Vec<Grant>>,
}

pub(crate) async fn find_principal(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
    now: OffsetDateTime,
) -> Result<Option<Principal>, sqlx::Error> {
    principal_row(executor, None, Some(token_hash), now).await
}

pub(crate) async fn find_principal_of_user(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
    now: OffsetDateTime,
) -> Result<Option<Principal>, sqlx::Error> {
    principal_row(executor, Some(user_id), None, now).await
}

async fn principal_row(
    executor: impl PgExecutor<'_>,
    user_id: Option<UserId>,
    token_hash: Option<&[u8]>,
    now: OffsetDateTime,
) -> Result<Option<Principal>, sqlx::Error> {
    let row = sqlx::query_as!(
        PrincipalRow,
        r#"SELECT users.id AS "user_id: UserId", users.display_name,
                  coalesce(array_agg(DISTINCT roles.name ORDER BY roles.name)
                           FILTER (WHERE roles.scope = 'global'), '{}') AS "roles!",
                  coalesce(jsonb_agg(jsonb_build_object(
                               'permission', role_permissions.permission,
                               'scope', CASE WHEN role_assignments.scope = 'global' THEN NULL
                                             ELSE jsonb_build_object('kind', role_assignments.scope,
                                                                     'id', role_assignments.scope_id)
                                        END))
                           FILTER (WHERE role_permissions.permission IS NOT NULL),
                           '[]') AS "grants!: Json<Vec<Grant>>"
           FROM users
           LEFT JOIN role_assignments ON role_assignments.user_id = users.id
                AND (role_assignments.expires_at IS NULL OR role_assignments.expires_at > $3)
           LEFT JOIN roles ON roles.id = role_assignments.role_id
           LEFT JOIN role_permissions ON role_permissions.role_id = role_assignments.role_id
           WHERE (users.id = $1
                  OR users.id = (SELECT user_id FROM sessions WHERE token_hash = $2 AND expires_at > $3))
             AND users.disabled_at IS NULL
           GROUP BY users.id"#,
        user_id.map(UserId::as_uuid),
        token_hash,
        now,
    )
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| Principal {
        user_id: row.user_id,
        display_name: row.display_name,
        roles: row.roles,
        grants: row.grants.0,
    }))
}

pub(crate) async fn delete_session(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM sessions WHERE token_hash = $1", token_hash)
        .execute(executor)
        .await
        .map(drop)
}

pub(crate) async fn delete_expired_sessions(
    executor: impl PgExecutor<'_>,
    now: OffsetDateTime,
    limit: i64,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        "DELETE FROM sessions WHERE token_hash IN
         (SELECT token_hash FROM sessions WHERE expires_at <= $1 LIMIT $2)",
        now,
        limit,
    )
    .execute(executor)
    .await
    .map(|done| done.rows_affected())
}

struct UserRow {
    id: UserId,
    display_name: String,
    roles: Json<Vec<HeldRole>>,
    email: Option<String>,
    username: Option<String>,
    created_at: OffsetDateTime,
    signed_in_at: Option<OffsetDateTime>,
    disabled_at: Option<OffsetDateTime>,
}

pub(crate) async fn list_users(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<UserSummary>, sqlx::Error> {
    let rows = sqlx::query_as!(
        UserRow,
        r#"SELECT users.id AS "id: UserId", users.display_name,
                  coalesce((SELECT jsonb_agg(jsonb_build_object('id', roles.id, 'key', roles.key,
                                                                'name', roles.name)
                                             ORDER BY roles.name)
                            FROM role_assignments JOIN roles ON roles.id = role_assignments.role_id
                            WHERE role_assignments.user_id = users.id
                              AND role_assignments.scope = 'global'
                              AND (role_assignments.expires_at IS NULL
                                   OR role_assignments.expires_at > now())),
                           '[]') AS "roles!: Json<Vec<HeldRole>>",
                  users.email, local_accounts.username AS "username?", users.created_at,
                  users.signed_in_at, users.disabled_at
           FROM users LEFT JOIN local_accounts ON local_accounts.user_id = users.id
           ORDER BY users.display_name, users.id"#,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| UserSummary {
            id: row.id,
            display_name: row.display_name,
            roles: row.roles.0,
            email: row.email,
            username: row.username,
            created_at: row.created_at,
            signed_in_at: row.signed_in_at,
            disabled_at: row.disabled_at,
        })
        .collect())
}

pub(crate) async fn user_with_email(
    executor: impl PgExecutor<'_>,
    email: &str,
) -> Result<Option<uuid::Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM users WHERE lower(email) = lower($1) LIMIT 1")
        .bind(email)
        .fetch_optional(executor)
        .await
}

pub(crate) async fn email_of(
    executor: impl PgExecutor<'_>,
    user: uuid::Uuid,
) -> Result<Option<String>, sqlx::Error> {
    Ok(
        sqlx::query_scalar::<_, Option<String>>("SELECT email FROM users WHERE id = $1")
            .bind(user)
            .fetch_optional(executor)
            .await?
            .flatten(),
    )
}

pub(crate) async fn is_turned_off(
    executor: impl PgExecutor<'_>,
    user: uuid::Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND disabled_at IS NOT NULL)",
    )
    .bind(user)
    .fetch_one(executor)
    .await
}

pub(crate) async fn holds_own_global_role(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM role_assignments \
         WHERE user_id = $1 AND scope = 'global' AND source <> 'directory' \
         AND (expires_at IS NULL OR expires_at > $2))",
    )
    .bind(user_id.as_uuid())
    .bind(now)
    .fetch_one(executor)
    .await
}

pub(crate) async fn is_global_role(
    executor: impl PgExecutor<'_>,
    key: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM roles WHERE key = $1 AND scope = 'global')")
        .bind(key)
        .fetch_one(executor)
        .await
}

pub(crate) async fn saved_setting(
    executor: impl PgExecutor<'_>,
    name: &str,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar("SELECT value FROM studio_settings WHERE name = $1")
        .bind(name)
        .fetch_optional(executor)
        .await
}

pub(crate) async fn save_setting(
    executor: impl PgExecutor<'_>,
    name: &str,
    value: &Value,
    by: UserId,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO studio_settings (name, value, saved_at, saved_by) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (name) DO UPDATE \
         SET value = EXCLUDED.value, saved_at = EXCLUDED.saved_at, saved_by = EXCLUDED.saved_by",
    )
    .bind(name)
    .bind(value)
    .bind(now)
    .bind(by.as_uuid())
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn sign_in_groups(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<(String, RoleKey)>, sqlx::Error> {
    sqlx::query("SELECT group_id, role_key FROM sign_in_groups")
        .fetch_all(executor)
        .await?
        .into_iter()
        .map(|row| Ok((row.try_get("group_id")?, row.try_get("role_key")?)))
        .collect()
}

pub(crate) async fn map_sign_in_group(
    executor: impl PgExecutor<'_>,
    group: &str,
    role: &RoleKey,
    by: UserId,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO sign_in_groups (group_id, role_key, saved_at, saved_by) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (group_id) DO UPDATE \
         SET role_key = EXCLUDED.role_key, saved_at = EXCLUDED.saved_at, saved_by = EXCLUDED.saved_by",
    )
    .bind(group)
    .bind(role.as_str())
    .bind(now)
    .bind(by.as_uuid())
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn unmap_sign_in_group(
    executor: impl PgExecutor<'_>,
    group: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM sign_in_groups WHERE group_id = $1")
        .bind(group)
        .execute(executor)
        .await
        .map(|done| done.rows_affected() > 0)
}
