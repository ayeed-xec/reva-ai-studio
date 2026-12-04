mod calls;
mod plan;

use std::collections::BTreeMap;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub(crate) use calls::{Call, Object, RoleBinding, send};
pub(crate) use plan::{Draft, Plan, execute, prepare};

use crate::access::ProjectRole;
use crate::serving::EngineModel;
use crate::sessions::{SETTINGS_MAP, TEMPLATE_MAP};

const LONGEST_REASON: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Cordon {
        server: String,
    },
    Uncordon {
        server: String,
    },
    Drain {
        server: String,
    },
    SetGroup {
        server: String,
        group: Option<String>,
    },
    RestartService {
        namespace: String,
        service: String,
    },
    AddUser {
        username: String,
        display_name: String,
        #[serde(default)]
        roles: Vec<ProjectRole>,
    },
    ActivateUser {
        username: String,
    },
    AssignRole {
        username: String,
        role: ProjectRole,
    },
    RemoveRole {
        username: String,
        role: ProjectRole,
    },
    DeactivateUser {
        username: String,
    },
    SetProjectRoles {
        username: String,
        roles: Vec<ProjectRole>,
    },
    StopSession {
        user: String,
        force: bool,
    },
    RestartSession {
        user: String,
    },
    EditSessionSettings {
        changes: BTreeMap<String, String>,
    },
    EditSessionTemplate {
        pod_yaml: String,
    },
    ExpandVolume {
        namespace: String,
        volume: String,
        size_gib: u32,
    },
    SnapshotVolume {
        namespace: String,
        volume: String,
    },
    DeleteVolume {
        namespace: String,
        volume: String,
    },
    ScanModelFolders {
        server: String,
    },
    DownloadModel {
        server: String,
        repository: String,
        folder: String,
        dataset: bool,
        token_secret: Option<String>,
    },
    RemoveModelFolder {
        server: String,
        folder: String,
        dataset: bool,
    },
    ScaleEngine {
        engine: String,
        running: bool,
    },
    TuneEngine {
        engine: String,
        gpu_memory_percent: Option<u8>,
        longest_request: Option<u32>,
    },
    SetToolCalling {
        engine: String,
        parser: Option<String>,
        chat_template: Option<String>,
    },
    SwitchModel {
        model: EngineModel,
    },
    AddEngine {
        tier: String,
        copy_from: String,
        model: EngineModel,
    },
    RemoveEngine {
        engine: String,
    },
    CopyUploadedModel {
        upload: Uuid,
        tier: String,
    },
    AddModelVolume {
        engine: String,
        copy_from: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "clusterops_risk", rename_all = "snake_case")]
pub(crate) enum Risk {
    Normal,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "clusterops_outcome", rename_all = "snake_case")]
pub(crate) enum Outcome {
    Done,
    PartlyDone,
    Failed,
    DryRun,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Refusal {
    #[error("{0}")]
    NothingToChange(String),
    #[error(
        "`{0}` is not a valid group name. Use letters, digits, `-`, `_` and `.`, up to 63 characters, such as student or researcher."
    )]
    BadGroup(String),
    #[error(
        "Write why you are making this change, in up to 500 characters. It goes in the change history."
    )]
    ReasonMissing,
    #[error(
        "This change can interrupt people's work, and your account may not make such changes. Ask a cluster administrator who may make high-risk changes."
    )]
    HighRiskNotAllowed,
    #[error("Type {0} exactly to confirm this change.")]
    NotConfirmed(String),
    #[error(
        "The cluster changed since you reviewed this change, so nothing was done. Review the change again and confirm the new version."
    )]
    ChangedSinceReview,
    #[error(
        "Another change to the cluster is running. Wait for it to finish, then review your change again."
    )]
    Busy,
    #[error("{0}")]
    NotAllowed(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    OutOfStep(String),
}

impl Refusal {
    pub(crate) fn status(&self) -> (StatusCode, &'static str) {
        match self {
            Self::NothingToChange(_) => (StatusCode::CONFLICT, "nothing_to_change"),
            Self::BadGroup(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_group"),
            Self::ReasonMissing => (StatusCode::UNPROCESSABLE_ENTITY, "reason_required"),
            Self::HighRiskNotAllowed => (StatusCode::FORBIDDEN, "high_risk_not_allowed"),
            Self::NotConfirmed(_) => (StatusCode::UNPROCESSABLE_ENTITY, "not_confirmed"),
            Self::ChangedSinceReview => (StatusCode::CONFLICT, "changed_since_review"),
            Self::Busy => (StatusCode::CONFLICT, "cluster_busy"),
            Self::NotAllowed(_) => (StatusCode::CONFLICT, "not_allowed"),
            Self::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_input"),
            Self::OutOfStep(_) => (StatusCode::CONFLICT, "upload_out_of_step"),
        }
    }
}

pub(crate) struct Approval<'a> {
    pub(crate) reason: &'a str,
    pub(crate) typed_name: Option<&'a str>,
    pub(crate) fingerprint: &'a str,
    pub(crate) may_take_high_risk: bool,
}

impl Action {
    pub(crate) fn risk(&self) -> Risk {
        match self {
            Self::Cordon { .. }
            | Self::Uncordon { .. }
            | Self::AddUser { .. }
            | Self::ActivateUser { .. }
            | Self::AssignRole { .. }
            | Self::RemoveRole { .. }
            | Self::SetProjectRoles { .. }
            | Self::RestartSession { .. }
            | Self::ExpandVolume { .. }
            | Self::SnapshotVolume { .. }
            | Self::ScanModelFolders { .. }
            | Self::DownloadModel { .. }
            | Self::CopyUploadedModel { .. }
            | Self::AddModelVolume { .. } => Risk::Normal,
            Self::Drain { .. }
            | Self::SetGroup { .. }
            | Self::RestartService { .. }
            | Self::DeactivateUser { .. }
            | Self::EditSessionTemplate { .. }
            | Self::DeleteVolume { .. }
            | Self::RemoveModelFolder { .. }
            | Self::ScaleEngine { .. }
            | Self::TuneEngine { .. }
            | Self::SetToolCalling { .. }
            | Self::SwitchModel { .. }
            | Self::AddEngine { .. }
            | Self::RemoveEngine { .. } => Risk::High,
            Self::StopSession { force, .. } => {
                if *force {
                    Risk::High
                } else {
                    Risk::Normal
                }
            }
            Self::EditSessionSettings { changes } => {
                if changes.contains_key(crate::sessions::PREEMPT_KEY) {
                    Risk::High
                } else {
                    Risk::Normal
                }
            }
        }
    }

    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Cordon { .. } => "cordon",
            Self::Uncordon { .. } => "uncordon",
            Self::Drain { .. } => "drain",
            Self::SetGroup { .. } => "set_group",
            Self::RestartService { .. } => "restart_service",
            Self::AddUser { .. } => "add_user",
            Self::ActivateUser { .. } => "activate_user",
            Self::AssignRole { .. } => "assign_role",
            Self::RemoveRole { .. } => "remove_role",
            Self::DeactivateUser { .. } => "deactivate_user",
            Self::SetProjectRoles { .. } => "set_project_roles",
            Self::StopSession { .. } => "stop_session",
            Self::RestartSession { .. } => "restart_session",
            Self::EditSessionSettings { .. } => "edit_session_settings",
            Self::EditSessionTemplate { .. } => "edit_session_template",
            Self::ExpandVolume { .. } => "expand_volume",
            Self::SnapshotVolume { .. } => "snapshot_volume",
            Self::DeleteVolume { .. } => "delete_volume",
            Self::ScanModelFolders { .. } => "scan_model_folders",
            Self::DownloadModel { .. } => "download_model",
            Self::RemoveModelFolder { .. } => "remove_model_folder",
            Self::ScaleEngine { .. } => "scale_engine",
            Self::TuneEngine { .. } => "tune_engine",
            Self::SetToolCalling { .. } => "set_tool_calling",
            Self::SwitchModel { .. } => "switch_model",
            Self::AddEngine { .. } => "add_engine",
            Self::RemoveEngine { .. } => "remove_engine",
            Self::CopyUploadedModel { .. } => "copy_uploaded_model",
            Self::AddModelVolume { .. } => "add_model_volume",
        }
    }

    pub(crate) fn target(&self) -> &str {
        match self {
            Self::Cordon { server }
            | Self::Uncordon { server }
            | Self::Drain { server }
            | Self::SetGroup { server, .. }
            | Self::ScanModelFolders { server } => server,
            Self::RestartService { service, .. } => service,
            Self::AddUser { username, .. }
            | Self::ActivateUser { username }
            | Self::AssignRole { username, .. }
            | Self::RemoveRole { username, .. }
            | Self::SetProjectRoles { username, .. }
            | Self::DeactivateUser { username } => username,
            Self::StopSession { user, .. } | Self::RestartSession { user } => user,
            Self::EditSessionSettings { .. } => SETTINGS_MAP,
            Self::EditSessionTemplate { .. } => TEMPLATE_MAP,
            Self::ExpandVolume { volume, .. }
            | Self::SnapshotVolume { volume, .. }
            | Self::DeleteVolume { volume, .. } => volume,
            Self::DownloadModel { folder, .. } | Self::RemoveModelFolder { folder, .. } => folder,
            Self::ScaleEngine { engine, .. }
            | Self::TuneEngine { engine, .. }
            | Self::SetToolCalling { engine, .. }
            | Self::RemoveEngine { engine }
            | Self::AddModelVolume { engine, .. } => engine,
            Self::SwitchModel { model } | Self::AddEngine { model, .. } => &model.engine,
            Self::CopyUploadedModel { tier, .. } => tier,
        }
    }
}

pub(crate) fn approve(plan: &Plan, approval: &Approval<'_>) -> Result<(), Refusal> {
    let reason = approval.reason.trim();
    if reason.is_empty() || reason.chars().count() > LONGEST_REASON {
        return Err(Refusal::ReasonMissing);
    }
    if plan.risk == Risk::High {
        if !approval.may_take_high_risk {
            return Err(Refusal::HighRiskNotAllowed);
        }
        let word = plan.action.target();
        if approval.typed_name.map(str::trim) != Some(word) {
            return Err(Refusal::NotConfirmed(word.to_owned()));
        }
    }
    if approval.fingerprint != plan.fingerprint {
        return Err(Refusal::ChangedSinceReview);
    }
    Ok(())
}

pub(crate) fn valid_group(group: &str) -> bool {
    let bytes = group.as_bytes();
    bytes.len() <= 63
        && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(byte))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn plan(action: Action) -> Plan {
        Plan::for_test(action, "fingerprint-1")
    }

    fn approval<'a>(reason: &'a str, typed: Option<&'a str>, high: bool) -> Approval<'a> {
        Approval {
            reason,
            typed_name: typed,
            fingerprint: "fingerprint-1",
            may_take_high_risk: high,
        }
    }

    #[test]
    fn a_normal_change_needs_only_a_reason() {
        let pause = plan(Action::Cordon {
            server: "worker-1".to_owned(),
        });

        assert_eq!(
            approve(&pause, &approval("  ", None, false)),
            Err(Refusal::ReasonMissing)
        );
        assert_eq!(
            approve(&pause, &approval("GPU fan check", None, false)),
            Ok(())
        );
    }

    #[test]
    fn a_high_risk_change_needs_the_permission_and_the_typed_name() {
        let drain = plan(Action::Drain {
            server: "worker-1".to_owned(),
        });

        assert_eq!(
            approve(&drain, &approval("Driver update", Some("worker-1"), false)),
            Err(Refusal::HighRiskNotAllowed)
        );
        assert_eq!(
            approve(&drain, &approval("Driver update", Some("worker-2"), true)),
            Err(Refusal::NotConfirmed("worker-1".to_owned()))
        );
        assert_eq!(
            approve(&drain, &approval("Driver update", Some("worker-1"), true)),
            Ok(())
        );
    }

    #[test]
    fn refuses_a_change_reviewed_against_an_older_cluster_state() {
        let pause = plan(Action::Cordon {
            server: "worker-1".to_owned(),
        });
        let stale = Approval {
            fingerprint: "fingerprint-0",
            ..approval("GPU fan check", None, false)
        };

        assert_eq!(approve(&pause, &stale), Err(Refusal::ChangedSinceReview));
    }

    #[test]
    fn reads_actions_by_their_kind() -> Result<(), serde_json::Error> {
        let action: Action = serde_json::from_value(
            json!({ "kind": "set_group", "server": "worker-1", "group": "student" }),
        )?;

        assert_eq!(action.risk(), Risk::High);
        assert_eq!(action.target(), "worker-1");
        assert!(valid_group("researcher"));
        assert!(!valid_group("bad group"));
        Ok(())
    }
}
