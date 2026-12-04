use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use serde_json::{Value, json};
use studio_cluster::kubernetes::Kind;

use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::models::{self, ScanState};
use crate::serving::NAMESPACE;

const ACCESS_REVIEWS: Kind = Kind::custom(
    "authorization.k8s.io",
    "v1",
    "selfsubjectaccessreviews",
    false,
);
const HELPER_IMAGE: &str = "reva-helper";

struct Right {
    group: &'static str,
    resource: &'static str,
    subresource: &'static str,
    verb: &'static str,
    namespaced: bool,
}

const fn right(group: &'static str, resource: &'static str, verb: &'static str) -> Right {
    Right {
        group,
        resource,
        subresource: "",
        verb,
        namespaced: true,
    }
}

const RIGHTS: [Right; 10] = [
    Right {
        namespaced: false,
        ..right("", "nodes", "list")
    },
    right("batch", "jobs", "list"),
    right("batch", "jobs", "create"),
    Right {
        subresource: "log",
        ..right("", "pods", "get")
    },
    right("", "pods", "delete"),
    right("", "persistentvolumeclaims", "get"),
    right("apps", "deployments", "patch"),
    right("production-stack.vllm.ai", "vllmruntimes", "create"),
    right("production-stack.vllm.ai", "vllmruntimes", "patch"),
    right("production-stack.vllm.ai", "vllmruntimes", "delete"),
];

#[derive(Debug, Serialize)]
pub(crate) struct ReadyCheck {
    label: String,
    ok: bool,
    detail: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct Readiness {
    dry_run_only: bool,
    ready: bool,
    checks: Vec<ReadyCheck>,
}

pub(crate) async fn readiness(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<Readiness>, ConsoleFailure> {
    let mut checks = vec![helper_check(&console.serving.helper_image)];
    for (server, state) in models::last_checks(&console).await? {
        checks.push(folder_check(&server, state, &console.serving.data_dir));
    }
    let mut missing = Vec::new();
    for wanted in &RIGHTS {
        if !allowed(&console, wanted).await? {
            missing.push(describe(wanted));
        }
    }
    checks.push(rights_check(&missing));
    Ok(Json(Readiness {
        dry_run_only: console.dry_run_only,
        ready: checks.iter().all(|check| check.ok),
        checks,
    }))
}

async fn allowed(console: &Console, wanted: &Right) -> Result<bool, ConsoleFailure> {
    let mut attributes = json!({
        "group": wanted.group,
        "resource": wanted.resource,
        "verb": wanted.verb,
    });
    if wanted.namespaced {
        attributes["namespace"] = json!(NAMESPACE);
    }
    if !wanted.subresource.is_empty() {
        attributes["subresource"] = json!(wanted.subresource);
    }
    let review: Value = console
        .cluster
        .create(
            ACCESS_REVIEWS,
            None,
            &json!({
                "apiVersion": "authorization.k8s.io/v1",
                "kind": "SelfSubjectAccessReview",
                "spec": { "resourceAttributes": attributes },
            }),
        )
        .await?;
    Ok(review["status"]["allowed"].as_bool() == Some(true))
}

fn describe(wanted: &Right) -> String {
    let resource = if wanted.subresource.is_empty() {
        wanted.resource.to_owned()
    } else {
        format!("{}/{}", wanted.resource, wanted.subresource)
    };
    let place = if wanted.namespaced {
        format!(" in {NAMESPACE}")
    } else {
        String::new()
    };
    format!("{} {resource}{place}", wanted.verb)
}

fn helper_check(image: &str) -> ReadyCheck {
    let ok = image.contains(HELPER_IMAGE);
    ReadyCheck {
        label: "The helper program image".to_owned(),
        ok,
        detail: if ok {
            format!(
                "{image} is the studio's own helper image, with the Hugging Face download tool."
            )
        } else {
            format!(
                "{image} is not the studio's helper image, so downloads on Model files fail. Set clusterops.serving.helper_image to ghcr.io/ayeed-xec/reva-helper:<version> in studio.toml."
            )
        },
    }
}

fn folder_check(server: &str, state: Option<ScanState>, data_dir: &str) -> ReadyCheck {
    let (ok, detail) = match state {
        Some(ScanState::Done) => (
            true,
            format!(
                "The last folder check ran on {server}: the helper image starts there and {data_dir} exists."
            ),
        ),
        Some(ScanState::Failed) => (
            false,
            format!(
                "The last folder check on {server} failed: the helper image could not start, or {data_dir} is not there. Read why under Fix a problem, then press Check folder sizes on Model files again."
            ),
        ),
        Some(ScanState::Running) => (
            false,
            format!("A folder check is running on {server}. Reload this page in a minute."),
        ),
        None => (
            false,
            format!(
                "Not checked yet. Press Check folder sizes for {server} on Model files: it proves the helper image starts there and {data_dir} exists."
            ),
        ),
    };
    ReadyCheck {
        label: format!("Model folder on {server}"),
        ok,
        detail,
    }
}

fn rights_check(missing: &[String]) -> ReadyCheck {
    ReadyCheck {
        label: "The studio's cluster key has the rights it needs".to_owned(),
        ok: missing.is_empty(),
        detail: if missing.is_empty() {
            "It may run helper programs, read their output and change model engines.".to_owned()
        } else {
            format!(
                "It may not: {}. Apply deploy/cluster/rancher/studio-roles.yaml as in SECURITY_REVIEW section 6.",
                missing.join(", ")
            )
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_each_missing_right_plainly() {
        assert_eq!(
            describe(&right("batch", "jobs", "create")),
            "create jobs in reva-inference"
        );
        assert_eq!(
            describe(&Right {
                subresource: "log",
                ..right("", "pods", "get")
            }),
            "get pods/log in reva-inference"
        );
        assert_eq!(
            describe(&Right {
                namespaced: false,
                ..right("", "nodes", "list")
            }),
            "list nodes"
        );
    }

    #[test]
    fn only_the_studio_helper_image_is_ready_and_unchecked_servers_are_not() {
        assert!(!helper_check("python:3.12-slim").ok);
        assert!(helper_check("ghcr.io/ayeed-xec/reva-helper:0.2.0").ok);
        assert!(folder_check("worker-1", Some(ScanState::Done), "/mnt/reva-data").ok);
        assert!(!folder_check("worker-1", None, "/mnt/reva-data").ok);
        assert!(!rights_check(&["create jobs in reva-inference".to_owned()]).ok);
        assert!(rights_check(&[]).ok);
    }
}
