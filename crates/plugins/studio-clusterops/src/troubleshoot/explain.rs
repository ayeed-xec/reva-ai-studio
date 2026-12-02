use serde::Serialize;

use crate::objects::{ContainerStatus, Pod};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Health {
    Running,
    Starting,
    Waiting,
    Crashing,
    CannotStart,
    Finished,
    Failed,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Diagnosis {
    pub(crate) health: Health,
    pub(crate) problem: Option<&'static str>,
}

const BAD_IMAGE: [&str; 3] = ["ImagePullBackOff", "ErrImagePull", "InvalidImageName"];

pub(crate) fn diagnose(pod: &Pod) -> Diagnosis {
    let statuses = &pod.status.container_statuses;
    let waiting = |reasons: &[&str]| {
        statuses.iter().any(|status| {
            status
                .state
                .waiting
                .as_ref()
                .and_then(|waiting| waiting.reason.as_deref())
                .is_some_and(|reason| reasons.contains(&reason))
        })
    };
    let health = |health, problem| Diagnosis { health, problem };
    if waiting(&["CrashLoopBackOff"]) {
        return health(
            Health::Crashing,
            Some(if statuses.iter().any(ran_out_of_memory) {
                "It runs out of memory and is stopped each time it starts. Give it a higher memory limit or smaller work."
            } else {
                "It keeps crashing when it starts. Read its log to see the last error."
            }),
        );
    }
    if waiting(&BAD_IMAGE) {
        return health(
            Health::CannotStart,
            Some(
                "Its program image could not be downloaded. Check the image name and that the server can reach the image registry.",
            ),
        );
    }
    if waiting(&["CreateContainerConfigError"]) {
        return health(
            Health::CannotStart,
            Some(
                "Its settings point at something that does not exist, such as a missing settings file or secret.",
            ),
        );
    }
    match pod.status.phase.as_deref() {
        Some("Running") if statuses.iter().all(|status| status.ready) => {
            health(Health::Running, None)
        }
        Some("Running") => health(
            Health::Starting,
            Some(
                "It is running but not ready to answer yet. Give it a few minutes, then read its log.",
            ),
        ),
        Some("Succeeded") => health(Health::Finished, None),
        Some("Failed") if pod.status.reason.as_deref() == Some("Evicted") => health(
            Health::Failed,
            Some("It was moved off its server because the server ran short of memory or disk."),
        ),
        Some("Failed") => health(
            Health::Failed,
            Some("It stopped with an error. Read its log to see the last error."),
        ),
        _ => health(Health::Waiting, None),
    }
}

fn ran_out_of_memory(status: &ContainerStatus) -> bool {
    status
        .last_state
        .terminated
        .as_ref()
        .and_then(|terminated| terminated.reason.as_deref())
        == Some("OOMKilled")
}

pub(crate) fn explain_event(reason: &str, message: &str) -> Option<&'static str> {
    match reason {
        "FailedScheduling" if message.contains("Insufficient nvidia.com") => Some(
            "No free GPU or GPU share of the kind it asks for. It starts when one frees up; stop other work on that kind of GPU to free one now.",
        ),
        "FailedScheduling" if message.contains("unbound immediate PersistentVolumeClaims") => Some(
            "The storage it needs is missing or has a different name. Check that its storage claim exists and is bound.",
        ),
        "FailedScheduling" if message.contains("node affinity") || message.contains("selector") => {
            Some(
                "No server in the group it asks for can take it. Check the server group on the Servers page.",
            )
        }
        "FailedScheduling" if message.contains("unschedulable") => Some(
            "The servers it may use are paused for maintenance. Allow new work on one of them.",
        ),
        "FailedScheduling" => Some("No server can take it right now."),
        "BackOff" => Some(
            "It keeps stopping, and the cluster waits longer before each restart. Read its log to see why.",
        ),
        "Failed" | "ErrImagePull" | "ImagePullBackOff" if message.contains("image") => Some(
            "Its program image could not be downloaded. Check the image name and that the server can reach the image registry.",
        ),
        "OOMKilling" | "OOMKilled" => {
            Some("It used more memory than it is allowed and was stopped.")
        }
        "Unhealthy" => {
            Some("Its health check failed. It may still be starting, or it may be stuck.")
        }
        "FailedMount" | "FailedAttachVolume" => {
            Some("Its storage could not be attached to the server.")
        }
        "Evicted" => Some(
            "It was moved off its server, usually because the server ran short of memory or disk.",
        ),
        "Killing" => Some("It was stopped on purpose: a restart, fewer copies, or a deletion."),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn pod(status: &serde_json::Value) -> Result<Pod, serde_json::Error> {
        serde_json::from_value(json!({ "metadata": { "name": "student-llm-0" }, "status": status }))
    }

    #[test]
    fn calls_a_crash_loop_crashing_and_names_memory_when_that_is_the_cause()
    -> Result<(), serde_json::Error> {
        let crashing = pod(&json!({
            "phase": "Running",
            "containerStatuses": [{
                "name": "engine",
                "restartCount": 7,
                "state": { "waiting": { "reason": "CrashLoopBackOff" } },
                "lastState": { "terminated": { "reason": "OOMKilled" } }
            }]
        }))?;

        let diagnosis = diagnose(&crashing);

        assert_eq!(diagnosis.health, Health::Crashing);
        assert!(
            diagnosis
                .problem
                .is_some_and(|text| text.contains("memory"))
        );
        Ok(())
    }

    #[test]
    fn tells_a_ready_program_from_one_still_starting() -> Result<(), serde_json::Error> {
        let ready = pod(
            &json!({ "phase": "Running", "containerStatuses": [{ "name": "router", "ready": true }] }),
        )?;
        let starting = pod(
            &json!({ "phase": "Running", "containerStatuses": [{ "name": "router", "ready": false }] }),
        )?;

        assert_eq!(
            diagnose(&ready),
            Diagnosis {
                health: Health::Running,
                problem: None
            }
        );
        assert_eq!(diagnose(&starting).health, Health::Starting);
        Ok(())
    }

    #[test]
    fn says_a_pending_program_waits_for_a_gpu_when_none_is_free() {
        let explanation = explain_event(
            "FailedScheduling",
            "0/5 nodes are available: 2 Insufficient nvidia.com/mig-2g.48gb.",
        );

        assert!(explanation.is_some_and(|text| text.starts_with("No free GPU")));
        assert!(
            explain_event(
                "FailedScheduling",
                "pod has unbound immediate PersistentVolumeClaims"
            )
            .is_some_and(|text| text.contains("storage"))
        );
        assert_eq!(explain_event("Pulled", "Successfully pulled image"), None);
    }
}
