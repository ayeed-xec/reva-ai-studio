use sqlx::types::Json;
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

use super::model::{
    AssignmentId, ChangeAction, PersonRef, Role, RoleId, RoleKey, RoleScope, RoleSource,
};
use crate::user::UserId;

const ROLES_LOCK: i64 = 0x726f_6c65_735f_6c6b;
const ROLES_MANAGE: &str = "roles.manage";

pub(crate) struct AssignmentRow {
    pub id: AssignmentId,
    pub user_id: UserId,
    pub user_name: String,
    pub role_id: RoleId,
    pub role_key: RoleKey,
    pub role_name: String,
    pub scope: RoleScope,
    pub scope_id: Option<Uuid>,
    pub source: RoleSource,
    pub granted_by: Option<Json<PersonRef>>,
    pub expires_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
}

pub(crate) struct NewAssignmentRow {
    pub id: AssignmentId,
    pub user: UserId,
    pub role: RoleId,
    pub scope: RoleScope,
    pub scope_id: Option<Uuid>,
    pub source: RoleSource,
    pub granted_by: Option<UserId>,
    pub expires_at: Option<OffsetDateTime>,
    pub now: OffsetDateTime,
}

pub(crate) struct ChangeRow<'a> {
    pub actor: Option<UserId>,
    pub request_id: &'a str,
    pub action: ChangeAction,
    pub role_id: Option<RoleId>,
    pub role_name: &'a str,
    pub user_id: Option<UserId>,
    pub scope: Option<RoleScope>,
    pub scope_id: Option<Uuid>,
    pub detail: serde_json::Value,
    pub at: OffsetDateTime,
}

pub(crate) struct HistoryRow {
    pub id: Uuid,
    pub at: OffsetDateTime,
    pub actor: Option<Json<PersonRef>>,
    pub request_id: String,
    pub action: ChangeAction,
    pub role_id: Option<RoleId>,
    pub role_name: String,
    pub person: Option<Json<PersonRef>>,
    pub scope: Option<RoleScope>,
    pub scope_id: Option<Uuid>,
    pub detail: serde_json::Value,
}

pub(crate) struct KeyedRole {
    pub id: RoleId,
    pub name: String,
}

pub(crate) struct HeldDirectoryRole {
    pub id: AssignmentId,
    pub role_id: RoleId,
    pub role_name: String,
    pub manages_roles: bool,
}

pub(crate) async fn lock(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT 1 AS "locked!" FROM pg_advisory_xact_lock($1)"#,
        ROLES_LOCK
    )
    .fetch_one(connection)
    .await
    .map(drop)
}

pub(crate) async fn roles(executor: impl PgExecutor<'_>) -> Result<Vec<Role>, sqlx::Error> {
    sqlx::query_as!(
        Role,
        r#"SELECT roles.id AS "id: RoleId", roles.key AS "key: RoleKey", roles.name,
                  roles.description, roles.scope AS "scope: RoleScope", roles.builtin,
                  array(SELECT permission FROM role_permissions
                        WHERE role_id = roles.id ORDER BY permission) AS "permissions!",
                  (SELECT count(*) FROM role_assignments
                   WHERE role_id = roles.id) AS "holders!"
           FROM roles ORDER BY roles.builtin DESC, roles.name"#,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn role(
    executor: impl PgExecutor<'_>,
    id: RoleId,
) -> Result<Option<Role>, sqlx::Error> {
    sqlx::query_as!(
        Role,
        r#"SELECT roles.id AS "id: RoleId", roles.key AS "key: RoleKey", roles.name,
                  roles.description, roles.scope AS "scope: RoleScope", roles.builtin,
                  array(SELECT permission FROM role_permissions
                        WHERE role_id = roles.id ORDER BY permission) AS "permissions!",
                  (SELECT count(*) FROM role_assignments
                   WHERE role_id = roles.id) AS "holders!"
           FROM roles WHERE roles.id = $1"#,
        id.as_uuid(),
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn insert_role(
    connection: &mut PgConnection,
    role: &Role,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO roles (id, key, name, description, scope, builtin, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, false, $6, $6)",
        role.id.as_uuid(),
        role.key.as_str(),
        role.name,
        role.description,
        role.scope as RoleScope,
        now,
    )
    .execute(connection)
    .await
    .map(drop)
}

pub(crate) async fn update_role(
    connection: &mut PgConnection,
    id: RoleId,
    name: &str,
    description: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE roles SET name = $2, description = $3, updated_at = $4 WHERE id = $1",
        id.as_uuid(),
        name,
        description,
        now,
    )
    .execute(connection)
    .await
    .map(drop)
}

pub(crate) async fn set_permissions(
    connection: &mut PgConnection,
    id: RoleId,
    permissions: &[String],
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM role_permissions WHERE role_id = $1 AND NOT (permission = ANY($2))",
        id.as_uuid(),
        permissions,
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!(
        "INSERT INTO role_permissions (role_id, permission, created_at, updated_at)
         SELECT $1, permission, $3, $3 FROM unnest($2::text[]) AS permission
         ON CONFLICT DO NOTHING",
        id.as_uuid(),
        permissions,
        now,
    )
    .execute(connection)
    .await
    .map(drop)
}

pub(crate) async fn delete_role(
    connection: &mut PgConnection,
    id: RoleId,
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM roles WHERE id = $1", id.as_uuid())
        .execute(connection)
        .await
        .map(drop)
}

pub(crate) async fn assignments(
    executor: impl PgExecutor<'_>,
    role: Option<RoleId>,
    user: Option<UserId>,
    only: Option<AssignmentId>,
) -> Result<Vec<AssignmentRow>, sqlx::Error> {
    sqlx::query_as!(
        AssignmentRow,
        r#"SELECT role_assignments.id AS "id: AssignmentId", users.id AS "user_id: UserId",
                  users.display_name AS user_name, roles.id AS "role_id: RoleId",
                  roles.key AS "role_key: RoleKey", roles.name AS role_name,
                  role_assignments.scope AS "scope: RoleScope", role_assignments.scope_id,
                  role_assignments.source AS "source: RoleSource",
                  (SELECT jsonb_build_object('id', granter.id, 'display_name', granter.display_name)
                   FROM users AS granter
                   WHERE granter.id = role_assignments.granted_by) AS "granted_by: Json<PersonRef>",
                  role_assignments.expires_at, role_assignments.created_at
           FROM role_assignments
           JOIN users ON users.id = role_assignments.user_id
           JOIN roles ON roles.id = role_assignments.role_id
           WHERE ($1::uuid IS NULL OR role_assignments.role_id = $1)
             AND ($2::uuid IS NULL OR role_assignments.user_id = $2)
             AND ($3::uuid IS NULL OR role_assignments.id = $3)
           ORDER BY users.display_name, roles.name, role_assignments.created_at"#,
        role.map(RoleId::as_uuid),
        user.map(UserId::as_uuid),
        only.map(AssignmentId::as_uuid),
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn insert_assignment(
    connection: &mut PgConnection,
    row: &NewAssignmentRow,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO role_assignments
             (id, user_id, role_id, scope, scope_id, source, granted_by, expires_at,
              created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)
         ON CONFLICT DO NOTHING
         RETURNING id",
        row.id.as_uuid(),
        row.user.as_uuid(),
        row.role.as_uuid(),
        row.scope as RoleScope,
        row.scope_id,
        row.source as RoleSource,
        row.granted_by.map(UserId::as_uuid),
        row.expires_at,
        row.now,
    )
    .fetch_optional(connection)
    .await
    .map(|inserted| inserted.is_some())
}

pub(crate) async fn delete_assignment(
    connection: &mut PgConnection,
    id: AssignmentId,
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM role_assignments WHERE id = $1", id.as_uuid())
        .execute(connection)
        .await
        .map(drop)
}

pub(crate) async fn managers(
    connection: &mut PgConnection,
    except: Option<AssignmentId>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(DISTINCT role_assignments.user_id) AS "managers!"
           FROM role_assignments
           JOIN role_permissions ON role_permissions.role_id = role_assignments.role_id
           WHERE role_permissions.permission = $1
             AND role_assignments.scope = 'global'
             AND role_assignments.expires_at IS NULL
             AND role_assignments.id IS DISTINCT FROM $2"#,
        ROLES_MANAGE,
        except.map(AssignmentId::as_uuid),
    )
    .fetch_one(connection)
    .await
}

pub(crate) async fn holds_admin(
    connection: &mut PgConnection,
    user: UserId,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM role_assignments JOIN roles ON roles.id = role_assignments.role_id
               WHERE role_assignments.user_id = $1 AND roles.key = 'admin'
                 AND (role_assignments.expires_at IS NULL OR role_assignments.expires_at > $2)
           ) AS "holds!""#,
        user.as_uuid(),
        now,
    )
    .fetch_one(connection)
    .await
}

pub(crate) async fn insert_change(
    connection: &mut PgConnection,
    change: ChangeRow<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO role_changes
             (id, actor_id, request_id, action, role_id, role_name, user_id, scope, scope_id,
              detail, at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11, $11)",
        Uuid::now_v7(),
        change.actor.map(UserId::as_uuid),
        change.request_id,
        change.action as ChangeAction,
        change.role_id.map(RoleId::as_uuid),
        change.role_name,
        change.user_id.map(UserId::as_uuid),
        change.scope as Option<RoleScope>,
        change.scope_id,
        change.detail,
        change.at,
    )
    .execute(connection)
    .await
    .map(drop)
}

pub(crate) async fn history(
    executor: impl PgExecutor<'_>,
    before: Option<OffsetDateTime>,
    limit: i64,
) -> Result<Vec<HistoryRow>, sqlx::Error> {
    sqlx::query_as!(
        HistoryRow,
        r#"SELECT role_changes.id, role_changes.at,
                  (SELECT jsonb_build_object('id', actor.id, 'display_name', actor.display_name)
                   FROM users AS actor WHERE actor.id = role_changes.actor_id) AS "actor: Json<PersonRef>",
                  role_changes.request_id, role_changes.action AS "action: ChangeAction",
                  role_changes.role_id AS "role_id: RoleId", role_changes.role_name,
                  (SELECT jsonb_build_object('id', person.id, 'display_name', person.display_name)
                   FROM users AS person WHERE person.id = role_changes.user_id) AS "person: Json<PersonRef>",
                  role_changes.scope AS "scope: RoleScope", role_changes.scope_id,
                  role_changes.detail
           FROM role_changes
           WHERE $1::timestamptz IS NULL OR role_changes.at < $1
           ORDER BY role_changes.at DESC, role_changes.id DESC
           LIMIT $2"#,
        before,
        limit,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn global_role(
    executor: impl PgExecutor<'_>,
    key: &RoleKey,
) -> Result<Option<KeyedRole>, sqlx::Error> {
    sqlx::query_as!(
        KeyedRole,
        r#"SELECT id AS "id: RoleId", name FROM roles WHERE key = $1 AND scope = 'global'"#,
        key.as_str(),
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn release_directory_roles(
    executor: impl PgExecutor<'_>,
    now: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        "UPDATE role_assignments SET source = 'system', updated_at = $1
         WHERE source = 'directory'",
        now,
    )
    .execute(executor)
    .await
    .map(|done| done.rows_affected())
}

pub(crate) async fn directory_roles(
    connection: &mut PgConnection,
    user: UserId,
) -> Result<Vec<HeldDirectoryRole>, sqlx::Error> {
    sqlx::query_as!(
        HeldDirectoryRole,
        r#"SELECT role_assignments.id AS "id: AssignmentId", roles.id AS "role_id: RoleId",
                  roles.name AS role_name,
                  EXISTS (SELECT 1 FROM role_permissions
                          WHERE role_permissions.role_id = roles.id
                            AND role_permissions.permission = $2) AS "manages_roles!"
           FROM role_assignments JOIN roles ON roles.id = role_assignments.role_id
           WHERE role_assignments.user_id = $1 AND role_assignments.source = 'directory'
             AND role_assignments.scope = 'global'"#,
        user.as_uuid(),
        ROLES_MANAGE,
    )
    .fetch_all(connection)
    .await
}

pub(crate) async fn unknown_keys(
    executor: impl PgExecutor<'_>,
    keys: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT wanted.key AS "key!" FROM unnest($1::text[]) AS wanted (key)
           WHERE NOT EXISTS (SELECT 1 FROM roles
                             WHERE roles.key = wanted.key AND roles.scope = 'global')
           ORDER BY wanted.key"#,
        keys,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn unheld(
    executor: impl PgExecutor<'_>,
    permissions: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT known.name AS "permission!" FROM unnest($1::text[]) AS known (name)
           WHERE NOT EXISTS (SELECT 1 FROM role_permissions
                             WHERE role_permissions.permission = known.name)
           ORDER BY known.name"#,
        permissions,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn granted_permissions(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!("SELECT DISTINCT permission FROM role_permissions ORDER BY permission")
        .fetch_all(executor)
        .await
}
