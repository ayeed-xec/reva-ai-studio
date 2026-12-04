use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use async_trait::async_trait;
use thiserror::Error;

use crate::provider::ComputeError;
use crate::workload::WorkloadPhase;

pub const NAMESPACE: &str = "reva-finetune";
pub const SETTINGS_MAP: &str = "finetune-config";
pub const TEMPLATE_MAP: &str = "finetune-pod-template";
pub const TEMPLATE_KEY: &str = "pod.yaml";
pub const POD_PREFIX: &str = "aidaptiv-";
pub const JOB_PREFIX: &str = "aidaptiv-job-";
pub const HOME_PREFIX: &str = "finetune-home-";
pub const OFFLOAD_CLAIMS: &str = "offload_claims";
pub const HOME_SIZE: &str = "home_size";
pub const HOME_STORAGE_CLASS: &str = "home_storage_class";
pub const IDLE_TIMEOUT: &str = "idle_timeout_seconds";
pub const NODE_LABEL: &str = "node_label";

const USER_ID: &str = "${USER_ID}";
const HOME_CLAIM: &str = "${HOME_CLAIM}";
const OFFLOAD_CLAIM: &str = "${OFFLOAD_CLAIM}";
const IDLE_TIMEOUT_SECONDS: &str = "${IDLE_TIMEOUT_SECONDS}";
const LONGEST_NAME: usize = 63;
const MOST_SLOTS: u32 = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FinetuneSettings {
    pub values: BTreeMap<String, String>,
    pub template: Option<String>,
}

impl FinetuneSettings {
    pub fn value(&self, key: &str) -> Option<&str> {
        self.values
            .get(key)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
    }

    pub fn offload_slots(&self) -> Vec<String> {
        self.value(OFFLOAD_CLAIMS)
            .map(offload_slots)
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionPod {
    pub name: String,
    pub claims: Vec<String>,
    pub finished: bool,
    pub stopping: bool,
}

impl SessionPod {
    pub fn user(&self) -> Option<&str> {
        self.name.strip_prefix(POD_PREFIX)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeClaim {
    pub name: String,
    pub size: String,
    pub storage_class: String,
}

#[async_trait]
pub trait FinetuneSpace: Send + Sync {
    async fn settings(&self) -> Result<FinetuneSettings, ComputeError>;

    async fn session_pods(&self) -> Result<Vec<SessionPod>, ComputeError>;

    async fn has_claim(&self, name: &str) -> Result<bool, ComputeError>;

    async fn create_home(&self, home: &HomeClaim) -> Result<(), ComputeError>;

    async fn start_pod(&self, name: &str, manifest: &str) -> Result<(), ComputeError>;

    async fn stop_pod(&self, name: &str, grace: Duration) -> Result<(), ComputeError>;

    async fn start_job(&self, name: &str, manifest: &str) -> Result<(), ComputeError>;

    async fn job(&self, name: &str) -> Result<Option<WorkloadPhase>, ComputeError>;

    async fn stop_job(&self, name: &str, grace: Duration) -> Result<(), ComputeError>;

    async fn job_log(&self, name: &str, tail_lines: u32) -> Result<Option<String>, ComputeError>;
}

pub fn pod_name(username: &str) -> String {
    format!("{POD_PREFIX}{username}")
}

pub fn home_claim(rancher_user: &str) -> String {
    format!("{HOME_PREFIX}{rancher_user}")
}

pub fn offload_slots(listed: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    listed
        .split(|character: char| character == ',' || character == ';' || character.is_whitespace())
        .filter(|item| !item.is_empty())
        .flat_map(expand)
        .filter(|slot| seen.insert(slot.clone()))
        .collect()
}

fn expand(item: &str) -> Vec<String> {
    let Some((head, last)) = item.split_once("..") else {
        return vec![item.to_owned()];
    };
    let digits = head.len() - head.bytes().rev().take_while(u8::is_ascii_digit).count();
    let (prefix, first) = head.split_at(digits);
    match (first.parse::<u32>(), last.parse::<u32>()) {
        (Ok(first), Ok(last))
            if !prefix.is_empty() && first <= last && last - first < MOST_SLOTS =>
        {
            (first..=last)
                .map(|number| format!("{prefix}{number}"))
                .collect()
        }
        _ => vec![item.to_owned()],
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotHolder {
    pub slot: String,
    pub user: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OffloadUse {
    pub slots: Vec<SlotHolder>,
    pub running: Vec<String>,
}

impl OffloadUse {
    pub fn total(&self) -> usize {
        self.slots.len()
    }

    pub fn free(&self) -> usize {
        self.slots.iter().filter(|slot| slot.user.is_none()).count()
    }

    pub fn first_free(&self) -> Option<&str> {
        self.slots
            .iter()
            .find(|slot| slot.user.is_none())
            .map(|slot| slot.slot.as_str())
    }

    pub fn without_slot(&self) -> Vec<&str> {
        self.running
            .iter()
            .filter(|user| {
                !self
                    .slots
                    .iter()
                    .any(|slot| slot.user.as_deref() == Some(user.as_str()))
            })
            .map(String::as_str)
            .collect()
    }
}

pub fn offload_use(slots: &[String], pods: &[SessionPod]) -> OffloadUse {
    let live: Vec<&SessionPod> = pods
        .iter()
        .filter(|pod| !pod.finished && pod.user().is_some())
        .collect();
    OffloadUse {
        slots: slots
            .iter()
            .map(|slot| SlotHolder {
                slot: slot.clone(),
                user: live
                    .iter()
                    .find(|pod| pod.claims.iter().any(|claim| claim == slot))
                    .and_then(|pod| pod.user())
                    .map(str::to_owned),
            })
            .collect(),
        running: live
            .iter()
            .filter_map(|pod| pod.user())
            .map(str::to_owned)
            .collect(),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Placeholders<'a> {
    pub user_id: &'a str,
    pub home_claim: &'a str,
    pub offload_claim: &'a str,
    pub idle_timeout_seconds: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum RenderError {
    #[error(
        "the session template does not use {0}, so a session made from it would not get its own folders"
    )]
    NotUsed(&'static str),
    #[error(
        "{value:?} cannot go into the session template as {placeholder}: only lower-case letters, digits, dots and dashes are allowed, up to {LONGEST_NAME} characters"
    )]
    Unsafe {
        placeholder: &'static str,
        value: String,
    },
    #[error("the session template has a placeholder the studio does not fill in: {0}")]
    Unfilled(String),
}

pub fn render(template: &str, values: &Placeholders<'_>) -> Result<String, RenderError> {
    for (placeholder, value) in [
        (USER_ID, values.user_id),
        (HOME_CLAIM, values.home_claim),
        (OFFLOAD_CLAIM, values.offload_claim),
    ] {
        if !template.contains(placeholder) {
            return Err(RenderError::NotUsed(placeholder));
        }
        if !is_safe_name(value) {
            return Err(RenderError::Unsafe {
                placeholder,
                value: value.to_owned(),
            });
        }
    }
    let rendered = template
        .replace(USER_ID, values.user_id)
        .replace(HOME_CLAIM, values.home_claim)
        .replace(OFFLOAD_CLAIM, values.offload_claim)
        .replace(
            IDLE_TIMEOUT_SECONDS,
            &values.idle_timeout_seconds.to_string(),
        );
    match rendered.split_once("${") {
        Some((_, rest)) => {
            let name = rest.split_once('}').map_or(rest, |(name, _)| name);
            Err(RenderError::Unfilled(format!("${{{name}}}")))
        }
        None => Ok(rendered),
    }
}

pub fn is_safe_name(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() <= LONGEST_NAME
        && bytes
            .first()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && bytes
            .last()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-.".contains(byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = "metadata:\n  name: aidaptiv-${USER_ID}\nspec:\n  activeDeadlineSeconds: ${IDLE_TIMEOUT_SECONDS}\n  volumes:\n  - name: home\n    persistentVolumeClaim:\n      claimName: ${HOME_CLAIM}\n  - name: offload\n    persistentVolumeClaim:\n      claimName: ${OFFLOAD_CLAIM}\n";

    fn values() -> Placeholders<'static> {
        Placeholders {
            user_id: "priya",
            home_claim: "finetune-home-u-priya1",
            offload_claim: "finetune-offload-slot-2",
            idle_timeout_seconds: 7200,
        }
    }

    fn pod(name: &str, claims: &[&str], finished: bool) -> SessionPod {
        SessionPod {
            name: name.to_owned(),
            claims: claims.iter().map(|claim| (*claim).to_owned()).collect(),
            finished,
            stopping: false,
        }
    }

    #[test]
    fn reads_the_offload_slots_as_a_list_or_as_a_numbered_range() {
        let four = [
            "finetune-offload-slot-1",
            "finetune-offload-slot-2",
            "finetune-offload-slot-3",
            "finetune-offload-slot-4",
        ];
        assert_eq!(offload_slots("finetune-offload-slot-1..4"), four);
        assert_eq!(
            offload_slots(
                "finetune-offload-slot-1, finetune-offload-slot-2\nfinetune-offload-slot-3;finetune-offload-slot-4,"
            ),
            four
        );
        assert_eq!(
            offload_slots("finetune-offload-slot-1..2,finetune-offload-slot-2"),
            ["finetune-offload-slot-1", "finetune-offload-slot-2"]
        );
        assert_eq!(offload_slots(""), Vec::<String>::new());
        assert_eq!(offload_slots("slot-4..1"), ["slot-4..1"]);
        assert_eq!(offload_slots("1..4"), ["1..4"]);
    }

    #[test]
    fn counts_which_offload_slot_each_running_session_holds() {
        let slots = offload_slots("finetune-offload-slot-1..4");
        let pods = [
            pod(
                "aidaptiv-priya",
                &["finetune-home-u-1", "finetune-offload-slot-2"],
                false,
            ),
            pod("aidaptiv-ravi", &["finetune-offload-slot-1"], true),
            pod("aidaptiv-kiran", &["finetune-home-u-3"], false),
            pod("finetune-ssh-0", &["finetune-offload-slot-3"], false),
        ];

        let used = offload_use(&slots, &pods);

        assert_eq!(used.total(), 4);
        assert_eq!(used.free(), 3);
        assert_eq!(used.first_free(), Some("finetune-offload-slot-1"));
        assert_eq!(used.slots[1].user.as_deref(), Some("priya"));
        assert_eq!(used.running, ["priya", "kiran"]);
        assert_eq!(used.without_slot(), ["kiran"]);
    }

    #[test]
    fn no_slot_is_free_when_every_slot_is_held() {
        let slots = offload_slots("slot-1..2");
        let pods = [
            pod("aidaptiv-a", &["slot-1"], false),
            pod("aidaptiv-b", &["slot-2"], false),
        ];

        let used = offload_use(&slots, &pods);

        assert_eq!(used.free(), 0);
        assert_eq!(used.first_free(), None);
    }

    #[test]
    fn renders_the_template_for_one_person() -> Result<(), RenderError> {
        let rendered = render(TEMPLATE, &values())?;

        assert!(rendered.contains("name: aidaptiv-priya\n"));
        assert!(rendered.contains("claimName: finetune-home-u-priya1\n"));
        assert!(rendered.contains("claimName: finetune-offload-slot-2\n"));
        assert!(rendered.contains("activeDeadlineSeconds: 7200\n"));
        assert!(!rendered.contains("${"));
        Ok(())
    }

    #[test]
    fn refuses_values_that_could_change_the_shape_of_the_pod() {
        for user_id in [
            "priya\n  privileged: true",
            "Priya",
            "priya_k",
            "",
            "-priya",
        ] {
            let result = render(
                TEMPLATE,
                &Placeholders {
                    user_id,
                    ..values()
                },
            );
            assert!(
                matches!(result, Err(RenderError::Unsafe { .. })),
                "{user_id:?}"
            );
        }
    }

    #[test]
    fn refuses_a_template_without_its_folders_or_with_an_unknown_placeholder() {
        assert_eq!(
            render(&TEMPLATE.replace("${OFFLOAD_CLAIM}", "x"), &values()),
            Err(RenderError::NotUsed("${OFFLOAD_CLAIM}"))
        );
        assert_eq!(
            render(&format!("{TEMPLATE}  extra: ${{GPU_COUNT}}\n"), &values()),
            Err(RenderError::Unfilled("${GPU_COUNT}".to_owned()))
        );
    }

    #[test]
    fn names_the_pod_and_home_folder_the_way_the_cluster_does() {
        assert_eq!(pod_name("priya"), "aidaptiv-priya");
        assert_eq!(home_claim("u-priya1"), "finetune-home-u-priya1");
        assert!(is_safe_name("u-priya1"));
        assert!(!is_safe_name(&"a".repeat(64)));
    }
}
