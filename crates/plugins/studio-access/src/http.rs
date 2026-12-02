use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use studio_auth::roles::{
    self, Actor, Assignment, AssignmentId, Holders, NewAssignment, Role, RoleDraft, RoleEdit,
    RoleId,
};
use studio_auth::service;
use studio_plugin::{Caller, Catalogue, PluginState};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AccessError;
use crate::view::{
    CataloguePermission, CatalogueView, HistoryPage, PeopleRoles, PersonRoles, RoleList,
};

const REQUEST_ID: &str = "x-request-id";
const HISTORY_PAGE: usize = 50;

fn actor<'a>(caller: &'a Caller, headers: &'a HeaderMap) -> Actor<'a> {
    Actor {
        caller,
        request_id: headers
            .get(REQUEST_ID)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("unknown"),
    }
}

pub(crate) async fn roles(State(state): State<PluginState>) -> Result<Json<RoleList>, AccessError> {
    Ok(Json(RoleList {
        roles: roles::roles(state.db.pool()).await?,
    }))
}

pub(crate) async fn create_role(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Json(draft): Json<RoleDraft>,
) -> Result<(StatusCode, Json<Role>), AccessError> {
    let role = roles::create_role(
        state.db.pool(),
        &actor(&caller, &headers),
        &catalogue,
        draft,
        state.clock.now(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(role)))
}

pub(crate) async fn edit_role(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Path(role): Path<Uuid>,
    Json(edit): Json<RoleEdit>,
) -> Result<Json<Role>, AccessError> {
    Ok(Json(
        roles::edit_role(
            state.db.pool(),
            &actor(&caller, &headers),
            &catalogue,
            RoleId::from_uuid(role),
            edit,
            state.clock.now(),
        )
        .await?,
    ))
}

pub(crate) async fn delete_role(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Path(role): Path<Uuid>,
) -> Result<StatusCode, AccessError> {
    roles::delete_role(
        state.db.pool(),
        &actor(&caller, &headers),
        &catalogue,
        RoleId::from_uuid(role),
        state.clock.now(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn catalogue(catalogue: Catalogue) -> Json<CatalogueView> {
    Json(CatalogueView {
        permissions: catalogue
            .permissions()
            .map(|permission| CataloguePermission {
                key: permission.name(),
                scopable: catalogue.is_scopable(permission),
            })
            .collect(),
    })
}

pub(crate) async fn assignments(
    State(state): State<PluginState>,
) -> Result<Json<PeopleRoles>, AccessError> {
    let pool = state.db.pool();
    let mut held: HashMap<Uuid, Vec<Assignment>> = HashMap::new();
    for role in roles::roles(pool).await? {
        for assignment in roles::holders(pool, Holders::OfRole(role.id)).await? {
            held.entry(assignment.person.id.as_uuid())
                .or_default()
                .push(assignment);
        }
    }
    let people = service::users(pool)
        .await?
        .into_iter()
        .map(|user| PersonRoles {
            assignments: held.remove(&user.id.as_uuid()).unwrap_or_default(),
            id: user.id,
            display_name: user.display_name,
        })
        .collect();
    Ok(Json(PeopleRoles { people }))
}

pub(crate) async fn assign(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Json(assignment): Json<NewAssignment>,
) -> Result<(StatusCode, Json<Assignment>), AccessError> {
    let assignment = roles::assign(
        state.db.pool(),
        &actor(&caller, &headers),
        &catalogue,
        assignment,
        state.clock.now(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(assignment)))
}

pub(crate) async fn unassign(
    State(state): State<PluginState>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Path(assignment): Path<Uuid>,
) -> Result<StatusCode, AccessError> {
    roles::unassign(
        state.db.pool(),
        &actor(&caller, &headers),
        &catalogue,
        AssignmentId::from_uuid(assignment),
        state.clock.now(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct HistoryQuery {
    #[serde(default, with = "time::serde::rfc3339::option")]
    before: Option<OffsetDateTime>,
}

pub(crate) async fn history(
    State(state): State<PluginState>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<HistoryPage>, AccessError> {
    let limit = i64::try_from(HISTORY_PAGE).unwrap_or(50);
    let changes = roles::history(state.db.pool(), query.before, limit).await?;
    let next_before = if changes.len() == HISTORY_PAGE {
        changes.last().map(|change| change.at)
    } else {
        None
    };
    Ok(Json(HistoryPage {
        changes,
        next_before,
    }))
}
