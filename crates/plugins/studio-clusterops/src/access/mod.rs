mod actions;
mod directory;
mod role;

use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use studio_cluster::rancher::TokenMetadata;

pub(crate) use actions::{add_user, assign_role, deactivate_user, remove_role};
pub(crate) use role::ProjectRole;

use crate::config::Console;
use crate::error::ConsoleFailure;
use directory::{Directory, display_name, is_active};
use role::global_role_words;

const BASIC_SIGN_IN: &str = "user-base";
const BROWSER_SESSION: &str = "UI Session";
const ROLE_WARNING: &str = "Roles are defined in the studio's role files and changed there. Editing a role in Rancher's own role editor empties it and can lock everyone out. Follow the runbook Change a role definition.";

#[derive(Debug, Serialize)]
pub(crate) struct RoleHeld {
    role: ProjectRole,
    plain: &'static str,
    project: &'static str,
}

#[derive(Debug, Serialize)]
pub(crate) struct AccessKey {
    present: bool,
    last_used: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Person {
    id: String,
    username: String,
    display_name: String,
    active: bool,
    basic_sign_in_only: bool,
    extra_access: Vec<String>,
    roles: Vec<RoleHeld>,
    other_roles: Vec<String>,
    key: AccessKey,
}

#[derive(Debug, Serialize)]
pub(crate) struct RoleChoice {
    role: ProjectRole,
    name: &'static str,
    plain: &'static str,
}

#[derive(Debug, Serialize)]
pub(crate) struct PeopleList {
    people: Vec<Person>,
    roles: Vec<RoleChoice>,
}

#[derive(Debug, Serialize)]
pub(crate) struct RoleDefinition {
    id: String,
    name: String,
    plain: Option<&'static str>,
    built_in: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct RoleDefinitions {
    roles: Vec<RoleDefinition>,
    warning: &'static str,
}

pub(crate) async fn people(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<PeopleList>, ConsoleFailure> {
    let directory = Directory::load(&console).await?;
    let tokens = console.rancher.tokens().await?;
    let people = directory
        .users
        .iter()
        .map(|user| {
            let extra: Vec<String> = directory
                .global_roles(user)
                .into_iter()
                .filter(|role| *role != BASIC_SIGN_IN)
                .map(global_role_words)
                .collect();
            Person {
                id: user.id.clone(),
                username: user.username.clone().unwrap_or_default(),
                display_name: display_name(user),
                active: is_active(user),
                basic_sign_in_only: extra.is_empty(),
                extra_access: extra,
                roles: directory
                    .held(user)
                    .iter()
                    .map(|held| RoleHeld {
                        role: held.role,
                        plain: held.role.plain(),
                        project: held.role.project_name(),
                    })
                    .collect(),
                other_roles: directory.other_roles(user),
                key: key_of(&tokens, &user.id),
            }
        })
        .collect();
    Ok(Json(PeopleList {
        people,
        roles: ProjectRole::ALL
            .into_iter()
            .map(|role| RoleChoice {
                role,
                name: role.rancher_name(),
                plain: role.plain(),
            })
            .collect(),
    }))
}

pub(crate) async fn role_definitions(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<RoleDefinitions>, ConsoleFailure> {
    let templates = console.rancher.role_templates("project").await?;
    Ok(Json(RoleDefinitions {
        roles: templates
            .into_iter()
            .map(|template| RoleDefinition {
                plain: ProjectRole::ALL
                    .into_iter()
                    .find(|role| role.matches(&template.name))
                    .map(ProjectRole::plain),
                built_in: template.builtin,
                id: template.id,
                name: template.name,
            })
            .collect(),
        warning: ROLE_WARNING,
    }))
}

fn key_of(tokens: &[TokenMetadata], user_id: &str) -> AccessKey {
    let live: Vec<&TokenMetadata> = tokens
        .iter()
        .filter(|token| {
            token.user_id.as_deref() == Some(user_id)
                && !token.expired
                && token.description.as_deref() != Some(BROWSER_SESSION)
        })
        .collect();
    AccessKey {
        present: !live.is_empty(),
        last_used: live
            .iter()
            .filter_map(|token| token.last_used_at.clone())
            .max(),
    }
}
