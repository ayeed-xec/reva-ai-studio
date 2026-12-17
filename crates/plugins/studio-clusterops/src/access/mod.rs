mod actions;
pub(crate) mod changes;
mod directory;
mod role;

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_auth::error::AuthError;
use studio_auth::service as people;
use studio_auth::user::UserSummary;
use studio_cluster::rancher::User;
use studio_plugin::{Caller, Permission, PluginState};
use uuid::Uuid;

pub(crate) use actions::{
    activate_user, add_user, assign_role, deactivate_user, remove_role, set_project_roles,
};
pub(crate) use role::ProjectRole;

use crate::actions::{Action, Refusal, valid_group};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::service::{self, ActionRecord};
pub use directory::is_active;

const TURNED_ON: &str = "Cluster access turned on from People";
const TURNED_OFF: &str = "Cluster access turned off from People";

#[derive(Debug, Serialize)]
pub(crate) struct ClusterAccount {
    user: Uuid,
    username: Option<String>,
    on: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct ClusterAccounts {
    accounts: Vec<ClusterAccount>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ClusterAccessSwitch {
    on: bool,
}

pub(crate) async fn accounts(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<ClusterAccounts>, ConsoleFailure> {
    let studio = people::users(state.db.pool()).await?;
    let rancher = console.rancher.users(None).await?;
    let accounts = studio
        .iter()
        .map(|person| {
            let username = cluster_username(person);
            ClusterAccount {
                user: person.id.as_uuid(),
                on: username
                    .as_deref()
                    .and_then(|name| account(&rancher, name))
                    .is_some_and(is_active),
                username,
            }
        })
        .collect();
    Ok(Json(ClusterAccounts { accounts }))
}

pub(crate) async fn switch(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
    caller: Caller,
    Path(user): Path<Uuid>,
    Json(switch): Json<ClusterAccessSwitch>,
) -> Result<Json<ActionRecord>, ConsoleFailure> {
    let everyone = people::users(state.db.pool()).await?;
    let person = everyone
        .iter()
        .find(|person| person.id.as_uuid() == user)
        .ok_or_else(|| {
            ConsoleFailure::Missing(
                "This person is no longer on the People list. Reload the page.".to_owned(),
            )
        })?;
    let username = cluster_username(person).ok_or_else(|| {
        Refusal::Invalid(format!(
            "{} has no email address that can be used as a cluster username, so cluster access cannot be turned on.",
            person.display_name
        ))
    })?;
    if everyone.iter().any(|other| {
        other.id != person.id && cluster_username(other).as_deref() == Some(username.as_str())
    }) {
        return Err(Refusal::NotAllowed(format!(
            "Another person on the People list would get the same cluster username {username}, so cluster access for {} must be changed in Rancher.",
            person.display_name
        ))
        .into());
    }
    let rancher = console.rancher.users(None).await?;
    let action = match (switch.on, account(&rancher, &username)) {
        (true, None) => Action::AddUser {
            display_name: person.display_name.clone(),
            roles: project_roles(state.db.pool(), person).await?,
            username,
        },
        (true, Some(existing)) if !is_active(existing) => Action::ActivateUser { username },
        (false, Some(existing)) if is_active(existing) => Action::DeactivateUser { username },
        (true, Some(_)) => {
            return Err(Refusal::NothingToChange(format!(
                "{} already has cluster access.",
                person.display_name
            ))
            .into());
        }
        (false, _) => {
            return Err(Refusal::NothingToChange(format!(
                "{} has no cluster access to turn off.",
                person.display_name
            ))
            .into());
        }
    };
    let reason = if switch.on { TURNED_ON } else { TURNED_OFF };
    Ok(Json(
        service::apply_now(&state, &console, &caller, action, reason).await?,
    ))
}

fn account<'a>(rancher: &'a [User], username: &str) -> Option<&'a User> {
    rancher
        .iter()
        .find(|user| user.username.as_deref() == Some(username))
}

pub fn cluster_username(person: &UserSummary) -> Option<String> {
    let name = person.username.clone().or_else(|| {
        person
            .email
            .as_deref()
            .and_then(|email| email.split_once('@'))
            .map(|(local, _)| local.to_lowercase())
    })?;
    valid_group(&name).then_some(name)
}

async fn project_roles(pool: &PgPool, person: &UserSummary) -> Result<Vec<ProjectRole>, AuthError> {
    let finetune = people::roles_granting(pool, Permission::COMPUTE_RESEARCH_FINETUNE).await?;
    let research = people::roles_granting(pool, Permission::COMPUTE_RESEARCH).await?;
    Ok(if person.holds_any(&finetune) {
        vec![
            ProjectRole::InferenceResearcher,
            ProjectRole::FinetuneResearcher,
        ]
    } else if person.holds_any(&research) {
        vec![ProjectRole::InferenceResearcher]
    } else {
        vec![ProjectRole::InferenceStudent]
    })
}
