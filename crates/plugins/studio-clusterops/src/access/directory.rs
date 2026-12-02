use studio_cluster::rancher::{
    BindingFilter, GlobalRoleBinding, Project, ProjectRoleBinding, RoleTemplate, User,
};

use super::role::ProjectRole;
use crate::config::Console;
use crate::error::ConsoleFailure;

const PROJECT_CONTEXT: &str = "project";

pub(crate) struct Held<'a> {
    pub(crate) role: ProjectRole,
    pub(crate) binding: &'a ProjectRoleBinding,
}

pub(crate) struct Directory {
    pub(crate) users: Vec<User>,
    globals: Vec<GlobalRoleBinding>,
    bindings: Vec<ProjectRoleBinding>,
    pub(crate) templates: Vec<RoleTemplate>,
    projects: Vec<Project>,
}

impl Directory {
    pub(crate) async fn load(console: &Console) -> Result<Self, ConsoleFailure> {
        let rancher = &console.rancher;
        Ok(Self {
            users: rancher.users(None).await?,
            globals: rancher.global_role_bindings(None).await?,
            bindings: rancher
                .project_role_bindings(BindingFilter::default())
                .await?,
            templates: rancher.role_templates(PROJECT_CONTEXT).await?,
            projects: rancher.projects(&console.rancher_cluster).await?,
        })
    }

    pub(crate) fn user(&self, username: &str) -> Option<&User> {
        self.users
            .iter()
            .find(|user| user.username.as_deref() == Some(username))
    }

    pub(crate) fn project(&self, role: ProjectRole) -> Result<&Project, ConsoleFailure> {
        self.projects
            .iter()
            .find(|project| project.name == role.project_name())
            .ok_or_else(|| {
                ConsoleFailure::Missing(format!(
                    "Rancher has no project called {}, so {} cannot be given or removed here. Check the project name in Rancher.",
                    role.project_name(),
                    role.rancher_name()
                ))
            })
    }

    pub(crate) fn template(&self, role: ProjectRole) -> Result<&RoleTemplate, ConsoleFailure> {
        self.templates
            .iter()
            .find(|template| role.matches(&template.name))
            .ok_or_else(|| {
                ConsoleFailure::Missing(format!(
                    "Rancher has no project role called {}. The role definitions are kept in the studio's role files; use the Change a role definition runbook.",
                    role.rancher_name()
                ))
            })
    }

    pub(crate) fn held<'a>(&'a self, user: &'a User) -> Vec<Held<'a>> {
        self.bindings_of(user)
            .filter_map(|binding| {
                let template = self
                    .templates
                    .iter()
                    .find(|template| template.id == binding.role_template_id)?;
                let role = ProjectRole::ALL
                    .into_iter()
                    .find(|role| role.matches(&template.name))?;
                let project = self.project(role).ok()?;
                (project.id == binding.project_id).then_some(Held { role, binding })
            })
            .collect()
    }

    pub(crate) fn other_roles(&self, user: &User) -> Vec<String> {
        self.bindings_of(user)
            .filter(|binding| {
                !self
                    .held(user)
                    .iter()
                    .any(|held| held.binding.id == binding.id)
            })
            .map(|binding| {
                self.templates
                    .iter()
                    .find(|template| template.id == binding.role_template_id)
                    .map_or_else(|| binding.role_template_id.clone(), |t| t.name.clone())
            })
            .collect()
    }

    pub(crate) fn global_roles(&self, user: &User) -> Vec<&str> {
        self.globals
            .iter()
            .filter(|binding| binding.user_id.as_deref() == Some(user.id.as_str()))
            .map(|binding| binding.global_role_id.as_str())
            .collect()
    }

    fn bindings_of<'a>(&'a self, user: &'a User) -> impl Iterator<Item = &'a ProjectRoleBinding> {
        self.bindings
            .iter()
            .filter(|binding| binding.user_id.as_deref() == Some(user.id.as_str()))
    }
}

pub(crate) fn display_name(user: &User) -> String {
    user.name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .or(user.username.as_deref())
        .unwrap_or(&user.id)
        .to_owned()
}

pub(crate) fn is_active(user: &User) -> bool {
    user.enabled.unwrap_or(true)
}
