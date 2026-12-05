mod error;
mod model;
mod rules;
mod store;

use std::collections::BTreeSet;

use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use studio_plugin::{Catalogue, Permission, Scope};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tracing::warn;

pub use error::RoleError;
pub use model::{
    Actor, Assignment, AssignmentId, ChangeAction, HeldRole, Holders, InvalidRoleKey,
    NewAssignment, NewPerson, PersonRef, Role, RoleChange, RoleDraft, RoleEdit, RoleId, RoleKey,
    RoleScope, RoleSource,
};

use crate::persona::Persona;
use crate::user::UserId;
use model::scope_id;
use store::{AssignmentRow, ChangeRow, NewAssignmentRow};

const SYSTEM_REQUEST: &str = "system";
const LONGEST_PERSON_NAME: usize = 100;

pub async fn roles(pool: &PgPool) -> Result<Vec<Role>, RoleError> {
    Ok(store::roles(pool).await?)
}

pub async fn holders(pool: &PgPool, holders: Holders) -> Result<Vec<Assignment>, RoleError> {
    let (role, user) = match holders {
        Holders::OfRole(role) => (Some(role), None),
        Holders::OfPerson(user) => (None, Some(user)),
    };
    let rows = store::assignments(pool, role, user, None).await?;
    Ok(rows.into_iter().map(Assignment::from).collect())
}

pub async fn history(
    pool: &PgPool,
    before: Option<OffsetDateTime>,
    limit: i64,
) -> Result<Vec<RoleChange>, RoleError> {
    let rows = store::history(pool, before, limit).await?;
    Ok(rows
        .into_iter()
        .map(|row| RoleChange {
            id: row.id,
            at: row.at,
            actor: row.actor.map(|actor| actor.0),
            request_id: row.request_id,
            action: row.action,
            role_id: row.role_id,
            role_name: row.role_name,
            person: row.person.map(|person| person.0),
            scope: row.scope.and_then(|scope| scope.place(row.scope_id)),
            detail: row.detail,
        })
        .collect())
}

pub async fn create_role(
    pool: &PgPool,
    actor: &Actor<'_>,
    catalogue: &Catalogue,
    draft: RoleDraft,
    now: OffsetDateTime,
) -> Result<Role, RoleError> {
    let name = rules::role_name(&draft.name)?;
    let key = RoleKey::from_name(&name).map_err(|_| RoleError::UnusableName(name.clone()))?;
    let permissions = rules::permissions(catalogue, draft.scope, &draft.permissions)?;
    let mut transaction = begin(pool).await?;
    authorize(&mut transaction, actor, catalogue, &permissions, None, now).await?;
    let role = Role {
        id: RoleId::generate(),
        key,
        name,
        description: draft.description.trim().to_owned(),
        scope: draft.scope,
        builtin: false,
        permissions,
        holders: 0,
    };
    store::insert_role(&mut transaction, &role, now)
        .await
        .map_err(|error| name_taken(error, &role.name))?;
    store::set_permissions(&mut transaction, role.id, &role.permissions, now).await?;
    let detail = json!({ "permissions": role.permissions });
    record(
        &mut transaction,
        actor,
        ChangeAction::RoleCreated,
        &role,
        detail,
        now,
    )
    .await?;
    finish(transaction).await?;
    Ok(role)
}

pub async fn edit_role(
    pool: &PgPool,
    actor: &Actor<'_>,
    catalogue: &Catalogue,
    id: RoleId,
    edit: RoleEdit,
    now: OffsetDateTime,
) -> Result<Role, RoleError> {
    let name = rules::role_name(&edit.name)?;
    let mut transaction = begin(pool).await?;
    let before = store::role(&mut *transaction, id)
        .await?
        .ok_or(RoleError::RoleNotFound)?;
    if before.builtin && name != before.name {
        return Err(RoleError::BuiltinRenamed(before.name));
    }
    let mut permissions = rules::permissions(catalogue, before.scope, &edit.permissions)?;
    permissions.extend(
        before
            .permissions
            .iter()
            .filter(|name| catalogue.find(name).is_none())
            .cloned(),
    );
    permissions.sort();
    if before.key.as_str() == Persona::Admin.key()
        && !permissions
            .iter()
            .any(|name| name == Permission::ROLES_MANAGE.name())
    {
        return Err(RoleError::AdminKeepsRolesManage);
    }
    let touched: Vec<String> = before
        .permissions
        .iter()
        .chain(&permissions)
        .filter(|name| catalogue.find(name).is_some())
        .cloned()
        .collect();
    authorize(&mut transaction, actor, catalogue, &touched, None, now).await?;
    let description = edit.description.trim();
    store::update_role(&mut transaction, id, &name, description, now)
        .await
        .map_err(|error| name_taken(error, &name))?;
    store::set_permissions(&mut transaction, id, &permissions, now).await?;
    let after = store::role(&mut *transaction, id)
        .await?
        .ok_or(RoleError::RoleNotFound)?;
    let detail = json!({
        "before": { "name": before.name, "description": before.description, "permissions": before.permissions },
        "after": { "name": after.name, "description": after.description, "permissions": after.permissions },
    });
    record(
        &mut transaction,
        actor,
        ChangeAction::RoleEdited,
        &after,
        detail,
        now,
    )
    .await?;
    finish(transaction).await?;
    Ok(after)
}

pub async fn delete_role(
    pool: &PgPool,
    actor: &Actor<'_>,
    catalogue: &Catalogue,
    id: RoleId,
    now: OffsetDateTime,
) -> Result<(), RoleError> {
    let mut transaction = begin(pool).await?;
    let role = store::role(&mut *transaction, id)
        .await?
        .ok_or(RoleError::RoleNotFound)?;
    if role.builtin {
        return Err(RoleError::BuiltinDeleted(role.name));
    }
    if role.holders > 0 {
        return Err(RoleError::InUse {
            name: role.name,
            holders: role.holders,
        });
    }
    authorize(
        &mut transaction,
        actor,
        catalogue,
        &role.permissions,
        None,
        now,
    )
    .await?;
    store::delete_role(&mut transaction, id).await?;
    let detail = json!({ "permissions": role.permissions });
    record(
        &mut transaction,
        actor,
        ChangeAction::RoleDeleted,
        &role,
        detail,
        now,
    )
    .await?;
    finish(transaction).await
}

pub async fn assign(
    pool: &PgPool,
    actor: &Actor<'_>,
    catalogue: &Catalogue,
    assignment: NewAssignment,
    now: OffsetDateTime,
) -> Result<Assignment, RoleError> {
    let mut transaction = begin(pool).await?;
    let role = store::role(&mut *transaction, assignment.role)
        .await?
        .ok_or(RoleError::RoleNotFound)?;
    if RoleScope::of(assignment.scope) != role.scope {
        return Err(match role.scope {
            RoleScope::Global => RoleError::GlobalOnly(role.name),
            RoleScope::Batch => RoleError::BatchOnly(role.name),
            RoleScope::Lab => RoleError::LabOnly(role.name),
        });
    }
    if assignment.expires_at.is_some_and(|end| end <= now) {
        return Err(RoleError::EndInPast);
    }
    authorize(
        &mut transaction,
        actor,
        catalogue,
        &role.permissions,
        assignment.scope,
        now,
    )
    .await?;
    let id = grant(&mut transaction, actor, &role, &assignment, now).await?;
    let created = store::assignments(&mut *transaction, None, None, Some(id))
        .await?
        .pop()
        .ok_or(RoleError::AssignmentNotFound)?;
    finish(transaction).await?;
    Ok(Assignment::from(created))
}

pub async fn add_person(
    pool: &PgPool,
    actor: &Actor<'_>,
    catalogue: &Catalogue,
    person: NewPerson,
    now: OffsetDateTime,
) -> Result<UserId, RoleError> {
    let display_name = person.display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > LONGEST_PERSON_NAME {
        return Err(RoleError::PersonNameMissing);
    }
    let email = person.email.trim();
    if !email.contains('@') || email.chars().any(char::is_whitespace) {
        return Err(RoleError::EmailMissing);
    }
    let mut transaction = begin(pool).await?;
    let role = store::role(&mut *transaction, person.role)
        .await?
        .ok_or(RoleError::RoleNotFound)?;
    if role.scope != RoleScope::Global {
        return Err(RoleError::GlobalOnly(role.name));
    }
    authorize(
        &mut transaction,
        actor,
        catalogue,
        &role.permissions,
        None,
        now,
    )
    .await?;
    if crate::store::email_in_use(&mut *transaction, email).await? {
        return Err(RoleError::EmailTaken(email.to_owned()));
    }
    let user = UserId::generate();
    crate::store::insert_user(
        &mut *transaction,
        user,
        &crate::store::UserProfile {
            display_name,
            email: Some(email),
        },
    )
    .await?;
    let assignment = NewAssignment {
        user,
        role: role.id,
        scope: None,
        expires_at: None,
    };
    grant(&mut transaction, actor, &role, &assignment, now).await?;
    finish(transaction).await?;
    Ok(user)
}

async fn grant(
    connection: &mut PgConnection,
    actor: &Actor<'_>,
    role: &Role,
    assignment: &NewAssignment,
    now: OffsetDateTime,
) -> Result<AssignmentId, RoleError> {
    let row = NewAssignmentRow {
        id: AssignmentId::generate(),
        user: assignment.user,
        role: role.id,
        scope: role.scope,
        scope_id: scope_id(assignment.scope),
        source: RoleSource::Admin,
        granted_by: Some(actor.user()),
        expires_at: assignment.expires_at,
        now,
    };
    let inserted = store::insert_assignment(connection, &row)
        .await
        .map_err(|error| {
            if error
                .as_database_error()
                .is_some_and(sqlx::error::DatabaseError::is_foreign_key_violation)
            {
                RoleError::PersonNotFound
            } else {
                RoleError::Database(error)
            }
        })?;
    if !inserted {
        return Err(RoleError::AlreadyHolds(role.name.clone()));
    }
    let detail =
        json!({ "source": RoleSource::Admin, "expires_at": moment(assignment.expires_at) });
    record_assignment(
        connection,
        Some(actor),
        ChangeAction::Assigned,
        &row,
        &role.name,
        detail,
    )
    .await?;
    Ok(row.id)
}

pub async fn replace_builtin_role(
    pool: &PgPool,
    actor: &Actor<'_>,
    catalogue: &Catalogue,
    user: UserId,
    new_role: RoleId,
    now: OffsetDateTime,
) -> Result<(), RoleError> {
    let mut transaction = begin(pool).await?;
    let role = store::role(&mut *transaction, new_role)
        .await?
        .ok_or(RoleError::RoleNotFound)?;
    if role.scope != RoleScope::Global || !is_builtin_key(role.key.as_str()) {
        return Err(RoleError::NotBuiltinRole(role.name));
    }
    authorize(
        &mut transaction,
        actor,
        catalogue,
        &role.permissions,
        None,
        now,
    )
    .await?;
    let held = store::assignments(&mut *transaction, None, Some(user), None).await?;
    let mut already = false;
    for entry in held {
        if entry.scope != RoleScope::Global
            || entry.source != RoleSource::Admin
            || !is_builtin_key(entry.role_key.as_str())
        {
            continue;
        }
        if entry.role_id == role.id {
            already = true;
            continue;
        }
        store::delete_assignment(&mut transaction, entry.id).await?;
        store::insert_change(
            &mut transaction,
            ChangeRow {
                actor: Some(actor.user()),
                request_id: actor.request_id,
                action: ChangeAction::Unassigned,
                role_id: Some(entry.role_id),
                role_name: &entry.role_name,
                user_id: Some(entry.user_id),
                scope: Some(entry.scope),
                scope_id: entry.scope_id,
                detail: json!({ "source": entry.source, "expires_at": moment(entry.expires_at) }),
                at: now,
            },
        )
        .await?;
    }
    if !already {
        let assignment = NewAssignment {
            user,
            role: role.id,
            scope: None,
            expires_at: None,
        };
        grant(&mut transaction, actor, &role, &assignment, now).await?;
    }
    finish(transaction).await
}

const MANAGEMENT: &str = "management";

fn is_builtin_key(key: &str) -> bool {
    key == MANAGEMENT
        || [
            Persona::Student,
            Persona::Faculty,
            Persona::Researcher,
            Persona::Admin,
        ]
        .iter()
        .any(|persona| persona.key() == key)
}

pub async fn unassign(
    pool: &PgPool,
    actor: &Actor<'_>,
    catalogue: &Catalogue,
    id: AssignmentId,
    now: OffsetDateTime,
) -> Result<(), RoleError> {
    let mut transaction = begin(pool).await?;
    let held = store::assignments(&mut *transaction, None, None, Some(id))
        .await?
        .pop()
        .ok_or(RoleError::AssignmentNotFound)?;
    if held.source == RoleSource::Directory {
        return Err(RoleError::DirectoryManaged(held.role_name));
    }
    let role = store::role(&mut *transaction, held.role_id)
        .await?
        .ok_or(RoleError::RoleNotFound)?;
    let place = held.scope.place(held.scope_id);
    authorize(
        &mut transaction,
        actor,
        catalogue,
        &role.permissions,
        place,
        now,
    )
    .await?;
    store::delete_assignment(&mut transaction, id).await?;
    store::insert_change(
        &mut transaction,
        ChangeRow {
            actor: Some(actor.user()),
            request_id: actor.request_id,
            action: ChangeAction::Unassigned,
            role_id: Some(held.role_id),
            role_name: &held.role_name,
            user_id: Some(held.user_id),
            scope: Some(held.scope),
            scope_id: held.scope_id,
            detail: json!({ "source": held.source, "expires_at": moment(held.expires_at) }),
            at: now,
        },
    )
    .await?;
    finish(transaction).await
}

pub async fn unknown_role_keys<'a>(
    pool: &PgPool,
    keys: impl IntoIterator<Item = &'a RoleKey>,
) -> Result<Vec<String>, RoleError> {
    let keys: Vec<String> = keys
        .into_iter()
        .map(|key| key.as_str().to_owned())
        .collect();
    Ok(store::unknown_keys(pool, &keys).await?)
}

pub async fn unknown_permissions(
    pool: &PgPool,
    catalogue: &Catalogue,
) -> Result<Vec<String>, RoleError> {
    Ok(store::granted_permissions(pool)
        .await?
        .into_iter()
        .filter(|name| catalogue.find(name).is_none())
        .collect())
}

pub async fn give_unheld_permissions_to_admin(
    pool: &PgPool,
    catalogue: &Catalogue,
    now: OffsetDateTime,
) -> Result<Vec<String>, RoleError> {
    let known: Vec<String> = catalogue
        .permissions()
        .map(|permission| permission.name().to_owned())
        .collect();
    let mut transaction = begin(pool).await?;
    let unheld = store::unheld(&mut *transaction, &known).await?;
    let admin = store::global_role(&mut *transaction, &RoleKey::from(Persona::Admin))
        .await?
        .ok_or(RoleError::RoleNotFound)?;
    if unheld.is_empty() {
        return Ok(unheld);
    }
    let mut permissions = store::role(&mut *transaction, admin.id)
        .await?
        .ok_or(RoleError::RoleNotFound)?
        .permissions;
    permissions.extend(unheld.iter().cloned());
    store::set_permissions(&mut transaction, admin.id, &permissions, now).await?;
    store::insert_change(
        &mut transaction,
        ChangeRow {
            actor: None,
            request_id: SYSTEM_REQUEST,
            action: ChangeAction::RoleEdited,
            role_id: Some(admin.id),
            role_name: &admin.name,
            user_id: None,
            scope: None,
            scope_id: None,
            detail: json!({ "added": unheld, "reason": "new_permissions" }),
            at: now,
        },
    )
    .await?;
    transaction.commit().await?;
    Ok(unheld)
}

pub async fn ensure_role(
    pool: &PgPool,
    user: UserId,
    persona: Persona,
    now: OffsetDateTime,
) -> Result<bool, RoleError> {
    let mut transaction = begin(pool).await?;
    let given = give_system_role(&mut transaction, user, persona, now).await?;
    transaction.commit().await?;
    Ok(given)
}

pub(crate) async fn give_system_role(
    connection: &mut PgConnection,
    user: UserId,
    persona: Persona,
    now: OffsetDateTime,
) -> Result<bool, RoleError> {
    let role = store::global_role(&mut *connection, &RoleKey::from(persona))
        .await?
        .ok_or(RoleError::RoleNotFound)?;
    let row = global_row(user, role.id, RoleSource::System, now);
    let given = store::insert_assignment(connection, &row).await?;
    if given {
        let detail = json!({ "source": RoleSource::System, "expires_at": null });
        record_assignment(
            connection,
            None,
            ChangeAction::Assigned,
            &row,
            &role.name,
            detail,
        )
        .await?;
    }
    Ok(given)
}

pub async fn release_directory_roles(pool: &PgPool, now: OffsetDateTime) -> Result<u64, RoleError> {
    Ok(store::release_directory_roles(pool, now).await?)
}

pub async fn sync_directory(
    connection: &mut PgConnection,
    user: UserId,
    keys: &BTreeSet<RoleKey>,
    request_id: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    store::lock(connection).await?;
    let mut wanted = Vec::with_capacity(keys.len());
    for key in keys {
        if let Some(role) = store::global_role(&mut *connection, key).await? {
            wanted.push(role);
        } else {
            warn!(%key, "the directory group maps to a role that no longer exists");
        }
    }
    let held = store::directory_roles(connection, user).await?;
    for gone in held
        .iter()
        .filter(|held| wanted.iter().all(|role| role.id != held.role_id))
    {
        let keep = gone.manages_roles && store::managers(connection, Some(gone.id)).await? == 0;
        if !keep {
            store::delete_assignment(connection, gone.id).await?;
        }
        let (action, detail) = if keep {
            (ChangeAction::KeptLastAdmin, json!({}))
        } else {
            (ChangeAction::DirectorySync, json!({ "removed": true }))
        };
        store::insert_change(
            connection,
            directory_change(
                user,
                request_id,
                action,
                gone.role_id,
                &gone.role_name,
                detail,
                now,
            ),
        )
        .await?;
    }
    for role in wanted
        .iter()
        .filter(|role| held.iter().all(|held| held.role_id != role.id))
    {
        if store::insert_assignment(
            connection,
            &global_row(user, role.id, RoleSource::Directory, now),
        )
        .await?
        {
            store::insert_change(
                connection,
                directory_change(
                    user,
                    request_id,
                    ChangeAction::DirectorySync,
                    role.id,
                    &role.name,
                    json!({ "added": true }),
                    now,
                ),
            )
            .await?;
        }
    }
    Ok(())
}

fn directory_change<'a>(
    user: UserId,
    request_id: &'a str,
    action: ChangeAction,
    role_id: RoleId,
    role_name: &'a str,
    detail: Value,
    at: OffsetDateTime,
) -> ChangeRow<'a> {
    ChangeRow {
        actor: None,
        request_id,
        action,
        role_id: Some(role_id),
        role_name,
        user_id: Some(user),
        scope: Some(RoleScope::Global),
        scope_id: None,
        detail,
        at,
    }
}

fn global_row(
    user: UserId,
    role: RoleId,
    source: RoleSource,
    now: OffsetDateTime,
) -> NewAssignmentRow {
    NewAssignmentRow {
        id: AssignmentId::generate(),
        user,
        role,
        scope: RoleScope::Global,
        scope_id: None,
        source,
        granted_by: None,
        expires_at: None,
        now,
    }
}

async fn begin(pool: &PgPool) -> Result<Transaction<'static, Postgres>, RoleError> {
    let mut transaction = pool.begin().await?;
    store::lock(&mut transaction).await?;
    Ok(transaction)
}

async fn finish(mut transaction: Transaction<'static, Postgres>) -> Result<(), RoleError> {
    if store::managers(&mut transaction, None).await? == 0 {
        return Err(RoleError::LastAdmin);
    }
    transaction.commit().await?;
    Ok(())
}

async fn authorize(
    connection: &mut PgConnection,
    actor: &Actor<'_>,
    catalogue: &Catalogue,
    permissions: &[String],
    place: Option<Scope>,
    now: OffsetDateTime,
) -> Result<(), RoleError> {
    if !actor.caller.holds(Permission::ROLES_MANAGE) {
        return Err(RoleError::NotAllowed);
    }
    if rules::may_grant(actor.caller, catalogue, permissions, place)
        || store::holds_admin(connection, actor.user(), now).await?
    {
        Ok(())
    } else {
        Err(RoleError::Escalation)
    }
}

async fn record(
    connection: &mut PgConnection,
    actor: &Actor<'_>,
    action: ChangeAction,
    role: &Role,
    detail: Value,
    at: OffsetDateTime,
) -> Result<(), RoleError> {
    store::insert_change(
        connection,
        ChangeRow {
            actor: Some(actor.user()),
            request_id: actor.request_id,
            action,
            role_id: Some(role.id),
            role_name: &role.name,
            user_id: None,
            scope: None,
            scope_id: None,
            detail,
            at,
        },
    )
    .await?;
    Ok(())
}

async fn record_assignment(
    connection: &mut PgConnection,
    actor: Option<&Actor<'_>>,
    action: ChangeAction,
    row: &NewAssignmentRow,
    role_name: &str,
    detail: Value,
) -> Result<(), RoleError> {
    store::insert_change(
        connection,
        ChangeRow {
            actor: actor.map(Actor::user),
            request_id: actor.map_or(SYSTEM_REQUEST, |actor| actor.request_id),
            action,
            role_id: Some(row.role),
            role_name,
            user_id: Some(row.user),
            scope: Some(row.scope),
            scope_id: row.scope_id,
            detail,
            at: row.now,
        },
    )
    .await?;
    Ok(())
}

fn name_taken(error: sqlx::Error, name: &str) -> RoleError {
    if error
        .as_database_error()
        .is_some_and(sqlx::error::DatabaseError::is_unique_violation)
    {
        RoleError::NameTaken(name.to_owned())
    } else {
        RoleError::Database(error)
    }
}

fn moment(at: Option<OffsetDateTime>) -> Value {
    at.and_then(|at| at.format(&Rfc3339).ok())
        .map_or(Value::Null, Value::String)
}

impl From<AssignmentRow> for Assignment {
    fn from(row: AssignmentRow) -> Self {
        Self {
            id: row.id,
            person: PersonRef {
                id: row.user_id,
                display_name: row.user_name,
            },
            role: HeldRole {
                id: row.role_id,
                key: row.role_key,
                name: row.role_name,
            },
            scope: row.scope.place(row.scope_id),
            source: row.source,
            granted_by: row.granted_by.map(|granter| granter.0),
            expires_at: row.expires_at,
            created_at: row.created_at,
        }
    }
}
