use std::time::Duration;

use serde_json::Value;
use studio_cluster::kubernetes::{ClusterError, Kind, ObjectRef, Preconditions, Removal};

use super::Outcome;
use crate::config::Console;

const USER_BASE: &str = "user-base";
const POLLS: u32 = 60;
const POLL_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone)]
pub(crate) struct Object {
    pub(crate) kind: Kind,
    pub(crate) namespace: Option<String>,
    pub(crate) name: String,
}

impl Object {
    fn object(&self) -> ObjectRef<'_> {
        ObjectRef {
            kind: self.kind,
            namespace: self.namespace.as_deref(),
            name: &self.name,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Call {
    Patch {
        target: Object,
        patch: Value,
    },
    Create {
        kind: Kind,
        namespace: Option<String>,
        body: Value,
    },
    Apply {
        target: Object,
        body: Value,
    },
    Delete {
        target: Object,
        uid: Option<String>,
        grace_seconds: Option<u32>,
    },
    WaitUntilGone {
        target: Object,
    },
    AddUser {
        username: String,
        display_name: String,
        roles: Vec<RoleBinding>,
    },
    BindProjectRole {
        project_id: String,
        user_id: String,
        role_template_id: String,
    },
    UnbindProjectRole {
        binding_id: String,
    },
    Deactivate {
        user_id: String,
    },
    Activate {
        user_id: String,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct RoleBinding {
    pub(crate) project_id: String,
    pub(crate) role_template_id: String,
}

pub(crate) async fn run(console: &Console, calls: &[Call], summary: &str) -> (Outcome, String) {
    for (done, call) in calls.iter().enumerate() {
        if let Err(error) = send(console, call).await {
            return if done == 0 {
                (Outcome::Failed, format!("Nothing was changed: {error}."))
            } else {
                (
                    Outcome::PartlyDone,
                    format!(
                        "{done} of {} steps were done, then it stopped: {error}. Check the page and decide whether to try again.",
                        calls.len()
                    ),
                )
            };
        }
    }
    (Outcome::Done, format!("Done: {summary}."))
}

pub(crate) async fn send(console: &Console, call: &Call) -> Result<(), ClusterError> {
    match call {
        Call::Patch { target, patch } => console
            .cluster
            .patch(target.object(), patch)
            .await
            .map(|_| ()),
        Call::Create {
            kind,
            namespace,
            body,
        } => console
            .cluster
            .create(*kind, namespace.as_deref(), body)
            .await
            .map(|_| ()),
        Call::Apply { target, body } => console
            .cluster
            .apply(target.object(), body)
            .await
            .map(|_| ()),
        Call::Delete {
            target,
            uid,
            grace_seconds,
        } => console
            .cluster
            .delete(
                target.object(),
                &Removal {
                    preconditions: Preconditions {
                        uid: uid.clone(),
                        resource_version: None,
                    },
                    grace_period_seconds: *grace_seconds,
                },
            )
            .await
            .map(|_| ()),
        Call::WaitUntilGone { target } => wait_until_gone(console, target).await,
        Call::AddUser {
            username,
            display_name,
            roles,
        } => {
            let user = console.rancher.create_user(username, display_name).await?;
            console
                .rancher
                .create_global_role_binding(&user.id, USER_BASE)
                .await?;
            for role in roles {
                console
                    .rancher
                    .create_project_role_binding(&role.project_id, &user.id, &role.role_template_id)
                    .await?;
            }
            Ok(())
        }
        Call::BindProjectRole {
            project_id,
            user_id,
            role_template_id,
        } => console
            .rancher
            .create_project_role_binding(project_id, user_id, role_template_id)
            .await
            .map(|_| ()),
        Call::UnbindProjectRole { binding_id } => {
            let removed = console
                .rancher
                .delete_project_role_binding(binding_id)
                .await?;
            found(removed, "That access was already removed in Rancher")
        }
        Call::Deactivate { user_id } => {
            let changed = console.rancher.set_user_enabled(user_id, false).await?;
            found(changed, "Rancher no longer has this person")
        }
        Call::Activate { user_id } => {
            let changed = console.rancher.set_user_enabled(user_id, true).await?;
            found(changed, "Rancher no longer has this person")
        }
    }
}

fn found(present: bool, message: &str) -> Result<(), ClusterError> {
    if present {
        Ok(())
    } else {
        Err(ClusterError::Invalid(message.to_owned()))
    }
}

async fn wait_until_gone(console: &Console, target: &Object) -> Result<(), ClusterError> {
    for _ in 0..POLLS {
        let found: Option<Value> = console.cluster.get(target.object()).await?;
        if found.is_none() {
            return Ok(());
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
    Err(ClusterError::Invalid(format!(
        "{} is still shutting down after a minute, so it was not started again",
        target.name
    )))
}
