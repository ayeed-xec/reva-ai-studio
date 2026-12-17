use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_auth::roles::{self, Actor, Assignment, Holders, NewAssignment, Role, RoleError};
use studio_auth::service as accounts;
use studio_auth::user::UserId;
use studio_plugin::{Caller, Catalogue, Permission, PluginState, Problem, Scope};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::access::{Need, reach};
use crate::domain::LabId;
use crate::error::LabError;
use crate::store;

const REQUEST_ID: &str = "x-request-id";
const TEACH: Permission = Permission::new("people.teach");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TeamRole {
    Lead,
    #[default]
    Teacher,
}

impl TeamRole {
    fn key(self) -> &'static str {
        match self {
            Self::Lead => "lab_lead",
            Self::Teacher => "lab_teacher",
        }
    }

    fn of(key: &str) -> Option<Self> {
        [Self::Lead, Self::Teacher]
            .into_iter()
            .find(|role| role.key() == key)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct TeamMember {
    pub id: Uuid,
    pub display_name: String,
    pub role: TeamRole,
    #[serde(with = "time::serde::rfc3339::option")]
    pub until: Option<OffsetDateTime>,
}

pub(crate) struct Teams {
    by_lab: HashMap<Uuid, Vec<TeamMember>>,
}

impl Teams {
    pub(crate) async fn load(pool: &PgPool, now: OffsetDateTime) -> Result<Self, LabError> {
        let mut by_lab: HashMap<Uuid, Vec<TeamMember>> = HashMap::new();
        for role in roles::roles(pool).await? {
            let Some(team_role) = TeamRole::of(role.key.as_str()) else {
                continue;
            };
            for held in roles::holders(pool, Holders::OfRole(role.id)).await? {
                if let Some(Scope::Lab(lab)) = held.scope
                    && held.expires_at.is_none_or(|end| end > now)
                {
                    by_lab.entry(lab).or_default().push(TeamMember {
                        id: held.person.id.as_uuid(),
                        display_name: held.person.display_name,
                        role: team_role,
                        until: held.expires_at,
                    });
                }
            }
        }
        for members in by_lab.values_mut() {
            members.sort_by(|left, right| {
                (left.role, &left.display_name).cmp(&(right.role, &right.display_name))
            });
        }
        Ok(Self { by_lab })
    }

    pub(crate) fn of(&self, lab: LabId) -> Vec<TeamMember> {
        self.by_lab.get(&lab.as_uuid()).cloned().unwrap_or_default()
    }
}

pub(crate) struct Acting<'a> {
    pub caller: &'a Caller,
    pub catalogue: &'a Catalogue,
    pub request_id: &'a str,
}

impl<'a> Acting<'a> {
    pub(crate) fn of(caller: &'a Caller, catalogue: &'a Catalogue, headers: &'a HeaderMap) -> Self {
        Self {
            caller,
            catalogue,
            request_id: headers
                .get(REQUEST_ID)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default(),
        }
    }
}

#[derive(Default, Deserialize)]
pub(crate) struct Joining {
    #[serde(default)]
    role: TeamRole,
    #[serde(default, with = "time::serde::rfc3339::option")]
    until: Option<OffsetDateTime>,
}

async fn role_named(pool: &PgPool, role: TeamRole) -> Result<Role, LabError> {
    Ok(roles::roles(pool)
        .await?
        .into_iter()
        .find(|found| found.key.as_str() == role.key())
        .ok_or(RoleError::RoleNotFound)?)
}

fn delegate(acting: &Acting<'_>, role: &Role, lab: LabId) -> Caller {
    let scope = Scope::Lab(lab.as_uuid());
    role.permissions
        .iter()
        .filter_map(|name| acting.catalogue.find(name))
        .fold(
            Caller::new(acting.caller.user(), [Permission::ROLES_MANAGE]),
            |caller, permission| caller.granted_on(permission, scope),
        )
}

pub(crate) async fn appoint(
    state: &PluginState,
    acting: &Acting<'_>,
    lab: LabId,
    person: Uuid,
    role: TeamRole,
    until: Option<OffsetDateTime>,
) -> Result<(), LabError> {
    let pool = state.db.pool();
    let role = role_named(pool, role).await?;
    let delegate = delegate(acting, &role, lab);
    let actor = Actor {
        caller: &delegate,
        request_id: acting.request_id,
    };
    let assignment = NewAssignment {
        user: UserId::from_uuid(person),
        role: role.id,
        scope: Some(Scope::Lab(lab.as_uuid())),
        expires_at: until,
    };
    match roles::assign(
        pool,
        &actor,
        acting.catalogue,
        assignment,
        state.clock.now(),
    )
    .await
    {
        Ok(_) | Err(RoleError::AlreadyHolds(_)) => Ok(()),
        Err(RoleError::PersonNotFound) => Err(LabError::PersonNotFound),
        Err(error) => Err(error.into()),
    }
}

async fn release(
    state: &PluginState,
    acting: &Acting<'_>,
    lab: LabId,
    held: &Assignment,
) -> Result<(), LabError> {
    let pool = state.db.pool();
    let role = roles::roles(pool)
        .await?
        .into_iter()
        .find(|role| role.id == held.role.id)
        .ok_or(RoleError::RoleNotFound)?;
    let delegate = delegate(acting, &role, lab);
    let actor = Actor {
        caller: &delegate,
        request_id: acting.request_id,
    };
    Ok(roles::unassign(pool, &actor, acting.catalogue, held.id, state.clock.now()).await?)
}

async fn held_on(pool: &PgPool, lab: LabId, person: Uuid) -> Result<Vec<Assignment>, LabError> {
    Ok(
        roles::holders(pool, Holders::OfPerson(UserId::from_uuid(person)))
            .await?
            .into_iter()
            .filter(|held| {
                held.scope == Some(Scope::Lab(lab.as_uuid()))
                    && TeamRole::of(held.role.key.as_str()).is_some()
            })
            .collect(),
    )
}

async fn keep_a_lead(state: &PluginState, lab: LabId, leaving: Uuid) -> Result<(), LabError> {
    let pool = state.db.pool();
    if !store::is_published(pool, lab).await? {
        return Ok(());
    }
    let others = Teams::load(pool, state.clock.now())
        .await?
        .of(lab)
        .into_iter()
        .filter(|member| member.role == TeamRole::Lead && member.id != leaving)
        .count();
    if others == 0 {
        Err(LabError::LastLead)
    } else {
        Ok(())
    }
}

async fn ensure_faculty(pool: &PgPool, person: Uuid) -> Result<(), LabError> {
    let user = accounts::users(pool)
        .await?
        .into_iter()
        .find(|user| user.id.as_uuid() == person)
        .ok_or(LabError::PersonNotFound)?;
    if user.holds_any(&accounts::roles_granting(pool, TEACH).await?) {
        Ok(())
    } else {
        Err(LabError::NotFaculty(user.display_name))
    }
}

pub(crate) async fn join_team(
    state: &PluginState,
    acting: &Acting<'_>,
    (lab, person): (LabId, Uuid),
    joining: &Joining,
) -> Result<(), LabError> {
    reach(acting.caller, lab, Need::ManageTeam)?;
    let pool = state.db.pool();
    let mut tx = pool.begin().await?;
    store::lock_lab(&mut tx, lab)
        .await?
        .ok_or(LabError::LabNotFound)?;
    ensure_faculty(pool, person).await?;
    let held = held_on(pool, lab, person).await?;
    let others: Vec<&Assignment> = held
        .iter()
        .filter(|assignment| TeamRole::of(assignment.role.key.as_str()) != Some(joining.role))
        .collect();
    if others.len() == held.len() {
        if joining.role == TeamRole::Teacher
            && others
                .iter()
                .any(|assignment| assignment.role.key.as_str() == TeamRole::Lead.key())
        {
            keep_a_lead(state, lab, person).await?;
        }
        appoint(state, acting, lab, person, joining.role, joining.until).await?;
        for other in others {
            release(state, acting, lab, other).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn leave_team(
    state: &PluginState,
    acting: &Acting<'_>,
    (lab, person): (LabId, Uuid),
) -> Result<(), LabError> {
    reach(acting.caller, lab, Need::ManageTeam)?;
    let pool = state.db.pool();
    let mut tx = pool.begin().await?;
    store::lock_lab(&mut tx, lab)
        .await?
        .ok_or(LabError::LabNotFound)?;
    let held = held_on(pool, lab, person).await?;
    if held
        .iter()
        .any(|assignment| assignment.role.key.as_str() == TeamRole::Lead.key())
    {
        keep_a_lead(state, lab, person).await?;
    }
    for assignment in &held {
        release(state, acting, lab, assignment).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn join(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Path(path): Path<(LabId, Uuid)>,
    joining: Option<Json<Joining>>,
) -> Result<StatusCode, Problem> {
    let Json(joining) = joining.unwrap_or_default();
    let acting = Acting::of(&caller, &catalogue, &headers);
    join_team(&state, &acting, path, &joining).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn leave(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Path(path): Path<(LabId, Uuid)>,
) -> Result<StatusCode, Problem> {
    let acting = Acting::of(&caller, &catalogue, &headers);
    leave_team(&state, &acting, path).await?;
    Ok(StatusCode::NO_CONTENT)
}
