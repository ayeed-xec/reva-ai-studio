use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_auth::error::AuthError;
use studio_auth::roles::{self, Actor, RoleError, RoleId};
use studio_auth::service as people;
use studio_auth::user::{UserId, UserSummary};
use studio_plugin::events::AccountDisabled;
use studio_plugin::{Caller, Catalogue, PluginState, Problem};
use uuid::Uuid;

use super::{TURNED_OFF, account, cluster_username, is_active, project_roles};
use crate::actions::{Action, Outcome, Refusal};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::service;

const REQUEST_ID: &str = "x-request-id";
const ROLES_MATCH: &str = "Cluster roles matched to a role change from People";

#[derive(Debug, Deserialize)]
pub(crate) struct RoleReplacement {
    role: RoleId,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SignInSwitch {
    disabled: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ClusterRoles {
    NotOn,
    Updated,
    Unchanged,
    Failed,
}

#[derive(Debug, Serialize)]
pub(crate) struct RoleReplaced {
    cluster: ClusterRoles,
    detail: Option<String>,
}

pub(crate) enum PeopleFailure {
    Role(RoleError),
    Auth(AuthError),
    Console(ConsoleFailure),
    Missing,
    DisablingYourself,
    ChangingYourOwnRole,
    ClusterStillOn(String),
}

impl From<RoleError> for PeopleFailure {
    fn from(error: RoleError) -> Self {
        Self::Role(error)
    }
}

impl From<AuthError> for PeopleFailure {
    fn from(error: AuthError) -> Self {
        Self::Auth(error)
    }
}

impl From<ConsoleFailure> for PeopleFailure {
    fn from(error: ConsoleFailure) -> Self {
        Self::Console(error)
    }
}

impl IntoResponse for PeopleFailure {
    fn into_response(self) -> Response {
        match self {
            Self::Role(error) => Problem::from(error).into_response(),
            Self::Auth(error) => error.into_response(),
            Self::Console(error) => error.into_response(),
            Self::Missing => Problem::new(
                StatusCode::NOT_FOUND,
                "person_not_found",
                "This person is no longer on the People list. Reload the page.",
            )
            .into_response(),
            Self::ChangingYourOwnRole => Problem::new(
                StatusCode::CONFLICT,
                "changing_your_own_role",
                "You cannot change your own role. Ask another administrator to do it.",
            )
            .into_response(),
            Self::DisablingYourself => Problem::new(
                StatusCode::CONFLICT,
                "disabling_yourself",
                "You cannot disable your own account. Ask another administrator to do it.",
            )
            .into_response(),
            Self::ClusterStillOn(detail) => Problem::new(
                StatusCode::BAD_GATEWAY,
                "cluster_access_still_on",
                format!(
                    "Nothing was changed: their cluster account could not be turned off, so they can still sign in. {detail}"
                ),
            )
            .into_response(),
        }
    }
}

async fn person(state: &PluginState, user: Uuid) -> Result<UserSummary, PeopleFailure> {
    people::users(state.db.pool())
        .await?
        .into_iter()
        .find(|person| person.id.as_uuid() == user)
        .ok_or(PeopleFailure::Missing)
}

pub(crate) async fn replace_role(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
    caller: Caller,
    catalogue: Catalogue,
    headers: HeaderMap,
    Path(user): Path<Uuid>,
    Json(replacement): Json<RoleReplacement>,
) -> Result<Json<RoleReplaced>, PeopleFailure> {
    if caller.user().as_uuid() == user {
        return Err(PeopleFailure::ChangingYourOwnRole);
    }
    let actor = Actor {
        caller: &caller,
        request_id: headers
            .get(REQUEST_ID)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("unknown"),
    };
    roles::replace_builtin_role(
        state.db.pool(),
        &actor,
        &catalogue,
        UserId::from_uuid(user),
        replacement.role,
        state.clock.now(),
    )
    .await?;
    let (cluster, detail) = match follow_in_rancher(&state, &console, &caller, user).await {
        Ok(cluster) => (cluster, None),
        Err(failure) => (ClusterRoles::Failed, Some(failure_text(failure))),
    };
    Ok(Json(RoleReplaced { cluster, detail }))
}

fn failure_text(failure: PeopleFailure) -> String {
    match failure {
        PeopleFailure::Console(error) => error.to_string(),
        PeopleFailure::Role(error) => error.to_string(),
        PeopleFailure::Auth(error) => error.to_string(),
        PeopleFailure::ClusterStillOn(detail) => detail,
        PeopleFailure::Missing
        | PeopleFailure::DisablingYourself
        | PeopleFailure::ChangingYourOwnRole => "The person could not be found.".to_owned(),
    }
}

async fn follow_in_rancher(
    state: &PluginState,
    console: &Console,
    caller: &Caller,
    user: Uuid,
) -> Result<ClusterRoles, PeopleFailure> {
    let person = person(state, user).await?;
    let Some(username) = cluster_username(&person) else {
        return Ok(ClusterRoles::NotOn);
    };
    let rancher = console
        .rancher
        .users(None)
        .await
        .map_err(ConsoleFailure::from)?;
    if !account(&rancher, &username).is_some_and(is_active) {
        return Ok(ClusterRoles::NotOn);
    }
    let action = Action::SetProjectRoles {
        username,
        roles: project_roles(state.db.pool(), &person).await?,
    };
    match service::apply_now(state, console, caller, action, ROLES_MATCH).await {
        Ok(record) if matches!(record.outcome, Outcome::Failed | Outcome::PartlyDone) => {
            Err(PeopleFailure::ClusterStillOn(record.detail))
        }
        Ok(_) => Ok(ClusterRoles::Updated),
        Err(ConsoleFailure::Refused(Refusal::NothingToChange(_))) => Ok(ClusterRoles::Unchanged),
        Err(failure) => Err(failure.into()),
    }
}

pub(crate) async fn set_sign_in(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
    caller: Caller,
    Path(user): Path<Uuid>,
    Json(switch): Json<SignInSwitch>,
) -> Result<StatusCode, PeopleFailure> {
    if switch.disabled && caller.user().as_uuid() == user {
        return Err(PeopleFailure::DisablingYourself);
    }
    let person = person(&state, user).await?;
    if switch.disabled {
        turn_cluster_off(&state, &console, &caller, &person).await?;
    }
    if people::set_disabled(
        state.db.pool(),
        UserId::from_uuid(user),
        switch.disabled,
        state.clock.now(),
    )
    .await?
    {
        if switch.disabled {
            state.publish(&AccountDisabled {
                user: studio_plugin::UserId::from_uuid(user),
            });
        }
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(PeopleFailure::Missing)
    }
}

async fn turn_cluster_off(
    state: &PluginState,
    console: &Console,
    caller: &Caller,
    person: &UserSummary,
) -> Result<(), PeopleFailure> {
    let Some(username) = cluster_username(person) else {
        return Ok(());
    };
    let everyone = people::users(state.db.pool()).await?;
    if everyone.iter().any(|other| {
        other.id != person.id && cluster_username(other).as_deref() == Some(username.as_str())
    }) {
        return Err(PeopleFailure::ClusterStillOn(format!(
            "Another person on the People list would get the same cluster username {username}. Turn the Rancher account {username} off in Rancher, then disable {} again.",
            person.display_name
        )));
    }
    let rancher =
        console.rancher.users(None).await.map_err(|error| {
            PeopleFailure::ClusterStillOn(ConsoleFailure::from(error).to_string())
        })?;
    if !account(&rancher, &username).is_some_and(is_active) {
        return Ok(());
    }
    let record = service::apply_now(
        state,
        console,
        caller,
        Action::DeactivateUser { username },
        TURNED_OFF,
    )
    .await
    .map_err(|failure| PeopleFailure::ClusterStillOn(failure.to_string()))?;
    if matches!(record.outcome, Outcome::Failed | Outcome::PartlyDone) {
        return Err(PeopleFailure::ClusterStillOn(record.detail));
    }
    Ok(())
}
