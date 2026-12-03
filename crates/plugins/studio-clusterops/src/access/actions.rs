use serde_json::json;
use studio_cluster::rancher::User;

use super::directory::{Directory, display_name, is_active};
use super::role::ProjectRole;
use crate::actions::{Call, Draft, Refusal, RoleBinding, valid_group};
use crate::config::Console;
use crate::error::ConsoleFailure;

const LONGEST_DISPLAY_NAME: usize = 100;
const ADMINISTRATOR: &str = "admin";

fn existing<'a>(directory: &'a Directory, username: &str) -> Result<&'a User, ConsoleFailure> {
    directory.user(username).ok_or_else(|| {
        ConsoleFailure::Missing(format!(
            "Rancher has no person with the username {username}. Reload People to see the current list."
        ))
    })
}

fn role_words(directory: &Directory, user: &User) -> Vec<&'static str> {
    directory
        .held(user)
        .iter()
        .map(|held| held.role.plain())
        .collect()
}

pub(crate) async fn add_user(
    console: &Console,
    username: &str,
    display_name: &str,
    roles: &[ProjectRole],
) -> Result<Draft, ConsoleFailure> {
    let display_name = display_name.trim();
    if !valid_group(username) {
        return Err(Refusal::Invalid(format!(
            "`{username}` is not a valid username. Use letters, digits, `-`, `_` and `.`, up to 63 characters."
        ))
        .into());
    }
    if display_name.is_empty()
        || display_name.chars().count() > LONGEST_DISPLAY_NAME
        || display_name.chars().any(char::is_control)
    {
        return Err(Refusal::Invalid(
            "Write the person's full name, in up to 100 characters.".to_owned(),
        )
        .into());
    }
    let directory = Directory::load(console).await?;
    if directory.user(username).is_some() {
        return Err(Refusal::NothingToChange(format!(
            "{username} already has a Rancher account. Turn their cluster access on from People."
        ))
        .into());
    }
    let bindings = roles
        .iter()
        .map(|&role| {
            Ok(RoleBinding {
                project_id: directory.project(role)?.id.clone(),
                role_template_id: directory.template(role)?.id.clone(),
            })
        })
        .collect::<Result<Vec<_>, ConsoleFailure>>()?;
    let names: Vec<&str> = roles.iter().map(|role| role.rancher_name()).collect();
    let reach = if names.is_empty() {
        "basic sign-in only (User-Base). They can sign in but cannot use any model until you give them a project role.".to_owned()
    } else {
        format!(
            "basic sign-in (User-Base) and these roles: {}.",
            names.join(", ")
        )
    };
    Ok(Draft::guarded(
        format!("Add {username} to Rancher"),
        vec![
            format!("Creates the account {username} for {display_name} with {reach}"),
            "No password is set here and none is shown. Rancher asks the person to choose their own password at first sign-in.".to_owned(),
            "Set the first password in Rancher and share it only through an approved secure channel. The runbook Give a new person their first sign-in password lists the steps.".to_owned(),
        ],
        json!({ "user": null }),
        json!({ "user": {
            "username": username,
            "name": display_name,
            "enabled": true,
            "global_role": "User-Base",
            "project_roles": names,
        } }),
        vec![Call::AddUser {
            username: username.to_owned(),
            display_name: display_name.to_owned(),
            roles: bindings,
        }],
    ))
}

pub(crate) async fn activate_user(
    console: &Console,
    username: &str,
) -> Result<Draft, ConsoleFailure> {
    let directory = Directory::load(console).await?;
    let user = existing(&directory, username)?;
    if is_active(user) {
        return Err(Refusal::NothingToChange(format!("{username} can already sign in.")).into());
    }
    let words = role_words(&directory, user);
    Ok(Draft::guarded(
        format!("Turn {username} back on"),
        vec![
            format!(
                "{} can sign in to Rancher again with the roles they had before.",
                display_name(user)
            ),
            "Their password is not changed or shown here.".to_owned(),
        ],
        json!({ "user": username, "active": false, "can": words }),
        json!({ "user": username, "active": true, "can": words }),
        vec![Call::Activate {
            user_id: user.id.clone(),
        }],
    ))
}

pub(crate) async fn assign_role(
    console: &Console,
    username: &str,
    role: ProjectRole,
) -> Result<Draft, ConsoleFailure> {
    let directory = Directory::load(console).await?;
    let user = existing(&directory, username)?;
    if !is_active(user) {
        return Err(Refusal::NotAllowed(format!(
            "{username} is deactivated. A deactivated person cannot be given access."
        ))
        .into());
    }
    let held: Vec<ProjectRole> = directory.held(user).iter().map(|held| held.role).collect();
    if held.contains(&role) {
        return Err(Refusal::NothingToChange(format!(
            "{username} already has the role {}.",
            role.rancher_name()
        ))
        .into());
    }
    if role == ProjectRole::FinetuneResearcher
        && held.contains(&ProjectRole::InferenceStudent)
        && !held.iter().any(|other| other.is_researcher_level())
    {
        return Err(Refusal::NotAllowed(format!(
            "{username} is a student, and students may not fine-tune. Give them the Inference Researcher role first if they are an approved researcher."
        ))
        .into());
    }
    let template = directory.template(role)?;
    let project = directory.project(role)?;
    let mut impact = vec![format!(
        "{username} gets the role {} in the {} project: {}.",
        role.rancher_name(),
        project.name,
        role.plain().to_lowercase()
    )];
    if role == ProjectRole::InferenceAllTiers {
        impact.push(
            "This opens both the student and the researcher models. Give it only when it has been explicitly authorised."
                .to_owned(),
        );
    }
    if role == ProjectRole::FinetuneResearcher {
        impact.push(
            "They can start a fine-tuning session and use a GPU share and a home folder."
                .to_owned(),
        );
    }
    impact.push("Their other access does not change.".to_owned());
    let before = role_words(&directory, user);
    let mut after = before.clone();
    after.push(role.plain());
    Ok(Draft::guarded(
        format!("Give {username} the role {}", role.rancher_name()),
        impact,
        json!({ "user": username, "can": before }),
        json!({ "user": username, "can": after }),
        vec![Call::BindProjectRole {
            project_id: project.id.clone(),
            user_id: user.id.clone(),
            role_template_id: template.id.clone(),
        }],
    ))
}

pub(crate) async fn remove_role(
    console: &Console,
    username: &str,
    role: ProjectRole,
) -> Result<Draft, ConsoleFailure> {
    let directory = Directory::load(console).await?;
    let user = existing(&directory, username)?;
    let held = directory.held(user);
    let binding = held
        .iter()
        .find(|held| held.role == role)
        .map(|held| held.binding.id.clone())
        .ok_or_else(|| {
            Refusal::NothingToChange(format!(
                "{username} does not have the role {}.",
                role.rancher_name()
            ))
        })?;
    let mut impact = vec![format!(
        "{username} loses the role {} and can no longer: {}.",
        role.rancher_name(),
        role.plain().to_lowercase().replacen("can ", "", 1)
    )];
    if role == ProjectRole::FinetuneResearcher {
        impact.push(
            "A fine-tuning session that is already running keeps running until you stop it on Fine-tuning sessions. Their home folder is kept."
                .to_owned(),
        );
    }
    impact.push("Their other access does not change.".to_owned());
    let before = role_words(&directory, user);
    let after: Vec<&str> = before
        .iter()
        .copied()
        .filter(|words| *words != role.plain())
        .collect();
    Ok(Draft::guarded(
        format!("Remove the role {} from {username}", role.rancher_name()),
        impact,
        json!({ "user": username, "can": before }),
        json!({ "user": username, "can": after }),
        vec![Call::UnbindProjectRole {
            binding_id: binding,
        }],
    ))
}

pub(crate) async fn deactivate_user(
    console: &Console,
    username: &str,
) -> Result<Draft, ConsoleFailure> {
    let directory = Directory::load(console).await?;
    let user = existing(&directory, username)?;
    if directory.global_roles(user).contains(&ADMINISTRATOR) {
        return Err(Refusal::NotAllowed(format!(
            "{username} is a Rancher administrator. Change administrators in Rancher itself."
        ))
        .into());
    }
    if !is_active(user) {
        return Err(Refusal::NothingToChange(format!("{username} is already deactivated.")).into());
    }
    let words = role_words(&directory, user);
    Ok(Draft::guarded(
        format!("Deactivate {username}"),
        vec![
            format!(
                "{} can no longer sign in to Rancher or reach any model or fine-tuning session.",
                display_name(user)
            ),
            "Their roles and files are kept, so cluster access can be turned on again from People.".to_owned(),
            "A fine-tuning session that is running is not stopped by this. Stop it on Fine-tuning sessions.".to_owned(),
        ],
        json!({ "user": username, "active": true, "can": words }),
        json!({ "user": username, "active": false, "can": words }),
        vec![Call::Deactivate {
            user_id: user.id.clone(),
        }],
    ))
}

pub(crate) async fn set_project_roles(
    console: &Console,
    username: &str,
    roles: &[ProjectRole],
) -> Result<Draft, ConsoleFailure> {
    let directory = Directory::load(console).await?;
    let user = existing(&directory, username)?;
    if !is_active(user) {
        return Err(Refusal::NotAllowed(format!(
            "{username} is deactivated. A deactivated person cannot be given access."
        ))
        .into());
    }
    let held = directory.held(user);
    let mut calls = Vec::new();
    let mut gained = Vec::new();
    for &role in roles {
        if held.iter().all(|entry| entry.role != role) {
            calls.push(Call::BindProjectRole {
                project_id: directory.project(role)?.id.clone(),
                user_id: user.id.clone(),
                role_template_id: directory.template(role)?.id.clone(),
            });
            gained.push(role.rancher_name());
        }
    }
    let mut lost = Vec::new();
    for entry in &held {
        if entry.role != ProjectRole::InferenceAllTiers && !roles.contains(&entry.role) {
            calls.push(Call::UnbindProjectRole {
                binding_id: entry.binding.id.clone(),
            });
            lost.push(entry.role.rancher_name());
        }
    }
    if calls.is_empty() {
        return Err(Refusal::NothingToChange(format!(
            "{username} already has the cluster roles that match their role."
        ))
        .into());
    }
    let before = role_words(&directory, user);
    let after: Vec<&str> = held
        .iter()
        .map(|entry| entry.role)
        .filter(|role| !lost.contains(&role.rancher_name()))
        .chain(roles.iter().copied())
        .map(ProjectRole::plain)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(Draft::guarded(
        format!("Match the cluster roles of {username} to their role"),
        vec![
            format!("{username} gains: {}.", list(&gained)),
            format!("{username} loses: {}.", list(&lost)),
        ],
        json!({ "user": username, "can": before }),
        json!({ "user": username, "can": after }),
        calls,
    ))
}

fn list(names: &[&str]) -> String {
    if names.is_empty() {
        "nothing".to_owned()
    } else {
        names.join(", ")
    }
}
