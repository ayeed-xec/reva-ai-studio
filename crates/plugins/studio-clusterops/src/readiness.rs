use std::sync::Arc;

use axum::{Extension, Json};
use reqwest::StatusCode;
use reqwest::header::{ACCEPT, WWW_AUTHENTICATE};
use serde::Serialize;
use serde_json::{Value, json};
use studio_cluster::kubernetes::{Kind, ObjectRef};
use uuid::Uuid;

use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::models::{self, transfers};
use crate::objects::Pod;
use crate::serving::{self, engine};

const REVIEWS: Kind = Kind::custom(
    "authorization.k8s.io",
    "v1",
    "selfsubjectaccessreviews",
    false,
);
const STUDIO_HELPER: &str = "reva-helper";
const DOCKER_HUB: &str = "registry-1.docker.io";
const MANIFESTS: &str = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";
const VLLM: &str = "production-stack.vllm.ai";
const NEEDED: [(&str, &str, &str, &str, bool); 30] = [
    ("create", "batch", "jobs", "", true),
    ("list", "batch", "jobs", "", true),
    ("get", "", "pods", "log", true),
    ("get", "", "pods", "proxy", true),
    ("create", "", "pods", "proxy", true),
    ("update", "", "pods", "proxy", true),
    ("delete", "", "pods", "", true),
    ("get", "", "services", "proxy", true),
    ("list", "", "services", "", true),
    ("delete", "", "services", "", true),
    ("create", "", "secrets", "", true),
    ("patch", "", "secrets", "", true),
    ("delete", "", "secrets", "", true),
    ("list", VLLM, "vllmruntimes", "", true),
    ("create", VLLM, "vllmruntimes", "", true),
    ("patch", VLLM, "vllmruntimes", "", true),
    ("delete", VLLM, "vllmruntimes", "", true),
    ("get", VLLM, "cacheservers", "", true),
    ("patch", VLLM, "cacheservers", "", true),
    ("list", "apps", "deployments", "", true),
    ("delete", "apps", "deployments", "", true),
    ("get", "", "persistentvolumeclaims", "", true),
    ("list", "", "persistentvolumeclaims", "", true),
    ("create", "", "persistentvolumeclaims", "", true),
    ("list", "", "persistentvolumeclaims", "", false),
    ("get", "", "persistentvolumes", "", false),
    ("create", "", "persistentvolumes", "", false),
    (
        "get",
        "apiextensions.k8s.io",
        "customresourcedefinitions",
        "",
        false,
    ),
    ("list", "", "nodes", "", false),
    ("list", "", "pods", "", true),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Verdict {
    Ready,
    Warning,
    Blocked,
    Unknown,
}

#[derive(Debug, Serialize)]
pub(crate) struct Finding {
    id: &'static str,
    label: &'static str,
    verdict: Verdict,
    detail: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct Readiness {
    dry_run_only: bool,
    ready_to_leave_practice: bool,
    helper_image: String,
    data_dir: String,
    findings: Vec<Finding>,
}

pub(crate) async fn check(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<Readiness>, ConsoleFailure> {
    let findings = vec![
        helper_tool(&console),
        pull(&console).await,
        past_pulls(&console).await?,
        permissions(&console).await?,
        data_dir(&console).await?,
        uploads(&console).await,
        token(&console).await,
    ];
    let ready = findings
        .iter()
        .all(|finding| finding.verdict != Verdict::Blocked)
        && findings
            .iter()
            .filter(|finding| matches!(finding.id, "helper_tool" | "rbac"))
            .all(|finding| finding.verdict == Verdict::Ready);
    Ok(Json(Readiness {
        dry_run_only: console.dry_run_only,
        ready_to_leave_practice: ready,
        helper_image: console.serving.helper_image.clone(),
        data_dir: console.serving.data_dir.clone(),
        findings,
    }))
}

fn helper_tool(console: &Console) -> Finding {
    let image = &console.serving.helper_image;
    let (verdict, detail) = if !image.contains(STUDIO_HELPER) {
        (
            Verdict::Blocked,
            format!(
                "{image} is not the studio's helper image, so it has no Hugging Face hf command and downloads fail. Set helper_image to ghcr.io/ayeed-xec/reva-helper:<version>@sha256:<digest>."
            ),
        )
    } else if !image.contains("@sha256:") {
        (
            Verdict::Warning,
            format!(
                "{image} is the studio's helper image but is not pinned by digest. Add @sha256:<digest> from the release run so a re-pushed tag cannot change what runs."
            ),
        )
    } else {
        (
            Verdict::Ready,
            format!("{image} is the studio's helper image, pinned by digest."),
        )
    };
    Finding {
        id: "helper_tool",
        label: "The helper image has the download tool",
        verdict,
        detail,
    }
}

struct ImageName {
    registry: String,
    repository: String,
    reference: String,
}

fn image_name(image: &str) -> Option<ImageName> {
    let (named, digest) = match image.split_once('@') {
        Some((named, digest)) => (named, Some(digest)),
        None => (image, None),
    };
    let (registry, rest) = match named.split_once('/') {
        Some((first, rest))
            if first.contains('.') || first.contains(':') || first == "localhost" =>
        {
            (first.to_owned(), rest.to_owned())
        }
        _ => (DOCKER_HUB.to_owned(), named.to_owned()),
    };
    let (repository, tag) = match rest.rsplit_once(':') {
        Some((repository, tag)) if !tag.contains('/') => (repository.to_owned(), tag.to_owned()),
        _ => (rest, "latest".to_owned()),
    };
    let repository = if registry == DOCKER_HUB && !repository.contains('/') {
        format!("library/{repository}")
    } else {
        repository
    };
    if repository.is_empty() {
        return None;
    }
    Some(ImageName {
        registry,
        repository,
        reference: digest.map_or(tag, str::to_owned),
    })
}

fn challenge(header: &str) -> Option<(String, Option<String>)> {
    let rest = header.strip_prefix("Bearer ")?;
    let mut realm = None;
    let mut service = None;
    for part in rest.split(',') {
        let Some((key, value)) = part.trim().split_once('=') else {
            continue;
        };
        let value = value.trim_matches('"').to_owned();
        match key {
            "realm" => realm = Some(value),
            "service" => service = Some(value),
            _ => {}
        }
    }
    Some((realm?, service))
}

async fn registry_status(console: &Console, name: &ImageName) -> Result<StatusCode, ()> {
    let url = format!(
        "https://{}/v2/{}/manifests/{}",
        name.registry, name.repository, name.reference
    );
    let first = console
        .web
        .head(&url)
        .header(ACCEPT, MANIFESTS)
        .send()
        .await
        .map_err(|_| ())?;
    if first.status() != StatusCode::UNAUTHORIZED {
        return Ok(first.status());
    }
    let Some((realm, service)) = first
        .headers()
        .get(WWW_AUTHENTICATE)
        .and_then(|value| value.to_str().ok())
        .and_then(challenge)
    else {
        return Ok(StatusCode::UNAUTHORIZED);
    };
    let scope = format!("repository:{}:pull", name.repository);
    let mut query = vec![("scope", scope.as_str())];
    if let Some(service) = service.as_deref() {
        query.push(("service", service));
    }
    let body: Value = console
        .web
        .get(&realm)
        .query(&query)
        .send()
        .await
        .map_err(|_| ())?
        .json()
        .await
        .map_err(|_| ())?;
    let Some(token) = body["token"]
        .as_str()
        .or_else(|| body["access_token"].as_str())
    else {
        return Ok(StatusCode::UNAUTHORIZED);
    };
    console
        .web
        .head(&url)
        .header(ACCEPT, MANIFESTS)
        .bearer_auth(token)
        .send()
        .await
        .map(|response| response.status())
        .map_err(|_| ())
}

async fn pull(console: &Console) -> Finding {
    let image = &console.serving.helper_image;
    let finding = |verdict, detail| Finding {
        id: "helper_pull",
        label: "The helper image can be fetched",
        verdict,
        detail,
    };
    let Some(name) = image_name(image) else {
        return finding(Verdict::Blocked, format!("{image} is not an image name."));
    };
    match registry_status(console, &name).await {
        Ok(status) if status.is_success() => finding(
            Verdict::Ready,
            format!("{} has {image} and lets anyone fetch it.", name.registry),
        ),
        Ok(StatusCode::NOT_FOUND) => finding(
            Verdict::Blocked,
            format!(
                "{} has no image {image}. Check the name, tag and digest in helper_image.",
                name.registry
            ),
        ),
        Ok(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => finding(
            Verdict::Warning,
            format!(
                "{image} is private. The cluster fetches it only if the reva-inference space has a pull secret for {}.",
                name.registry
            ),
        ),
        Ok(status) => finding(
            Verdict::Unknown,
            format!(
                "{} answered {} when asked for {image}; try again later.",
                name.registry,
                status.as_u16()
            ),
        ),
        Err(()) => finding(
            Verdict::Unknown,
            format!(
                "The studio could not reach {} to look for {image}. The cluster may still reach it; the first download or folder check shows whether it can.",
                name.registry
            ),
        ),
    }
}

async fn past_pulls(console: &Console) -> Result<Finding, ConsoleFailure> {
    let pods: Vec<Pod> = console
        .cluster
        .list(
            Kind::PODS,
            Some(serving::NAMESPACE),
            &[("labelSelector", "reva.studio/purpose")],
        )
        .await?;
    let helpers: Vec<&Pod> = pods
        .iter()
        .filter(|pod| pod.metadata.labels.contains_key("reva.studio/purpose"))
        .collect();
    let failed: Vec<&str> = helpers
        .iter()
        .filter(|pod| {
            transfers::waiting_reason(pod)
                .is_some_and(|reason| transfers::PULL_FAILURES.contains(&reason.as_str()))
        })
        .map(|pod| pod.metadata.name.as_str())
        .collect();
    let ran = helpers.iter().any(|pod| {
        pod.status
            .phase
            .as_deref()
            .is_some_and(|phase| matches!(phase, "Running" | "Succeeded"))
    });
    let (verdict, detail) = match (failed.is_empty(), ran) {
        (false, _) => (
            Verdict::Blocked,
            format!(
                "The cluster could not fetch the helper image for {}. Fix helper_image, or give the reva-inference space a pull secret.",
                failed.join(", ")
            ),
        ),
        (true, true) => (
            Verdict::Ready,
            "Helper programs have started on the cluster before.".to_owned(),
        ),
        (true, false) => (
            Verdict::Unknown,
            "No helper program has run on the cluster yet. The first folder check after practice mode is off shows whether the cluster can fetch the image.".to_owned(),
        ),
    };
    Ok(Finding {
        id: "helper_ran",
        label: "Helper programs start on the cluster",
        verdict,
        detail,
    })
}

async fn permissions(console: &Console) -> Result<Finding, ConsoleFailure> {
    let mut missing = Vec::new();
    for (verb, group, resource, subresource, namespaced) in NEEDED {
        let mut attributes = json!({ "verb": verb, "group": group, "resource": resource });
        if !subresource.is_empty() {
            attributes["subresource"] = json!(subresource);
        }
        if namespaced {
            attributes["namespace"] = json!(serving::NAMESPACE);
        }
        let review = console
            .cluster
            .create(
                REVIEWS,
                None,
                &json!({
                    "apiVersion": "authorization.k8s.io/v1",
                    "kind": "SelfSubjectAccessReview",
                    "spec": { "resourceAttributes": attributes },
                }),
            )
            .await?;
        if review["status"]["allowed"] != json!(true) {
            let what = if subresource.is_empty() {
                resource.to_owned()
            } else {
                format!("{resource}/{subresource}")
            };
            missing.push(format!("{verb} {what}"));
        }
    }
    let (verdict, detail) = if missing.is_empty() {
        (
            Verdict::Ready,
            format!(
                "The studio's cluster account may do everything model files and serving need ({} checks).",
                NEEDED.len()
            ),
        )
    } else {
        (
            Verdict::Blocked,
            format!(
                "The studio's cluster account may not: {}. Ask the cluster administrator to add these to the studio's role (RUNBOOK 9.13, Cluster rights).",
                missing.join(", ")
            ),
        )
    };
    Ok(Finding {
        id: "rbac",
        label: "The studio's cluster account has the permissions it needs",
        verdict,
        detail,
    })
}

async fn engine_folder(console: &Console, name: &str) -> Result<Option<String>, ConsoleFailure> {
    let Some(claim) = console
        .cluster
        .get::<Value>(ObjectRef {
            kind: Kind::PERSISTENT_VOLUME_CLAIMS,
            namespace: Some(serving::NAMESPACE),
            name,
        })
        .await?
    else {
        return Ok(None);
    };
    let Some(volume_name) = claim["spec"]["volumeName"].as_str() else {
        return Ok(None);
    };
    let Some(volume) = console
        .cluster
        .get::<Value>(ObjectRef {
            kind: Kind::PERSISTENT_VOLUMES,
            namespace: None,
            name: volume_name,
        })
        .await?
    else {
        return Ok(None);
    };
    Ok(["hostPath", "local", "nfs"]
        .iter()
        .find_map(|source| volume["spec"][*source]["path"].as_str())
        .map(str::to_owned))
}

async fn data_dir(console: &Console) -> Result<Finding, ConsoleFailure> {
    let root = console.serving.data_dir.trim_end_matches('/');
    let runtimes: Vec<Value> = console
        .cluster
        .list(Kind::VLLM_RUNTIMES, Some(serving::NAMESPACE), &[])
        .await?;
    let mut inside = Vec::new();
    let mut outside = Vec::new();
    for runtime in &runtimes {
        let name = engine::name(runtime);
        match engine_folder(console, name).await? {
            Some(path) if path.starts_with(root) => inside.push(format!("{name} ({path})")),
            Some(path) => outside.push(format!("{name} ({path})")),
            None => {}
        }
    }
    let (verdict, detail) = match (inside.is_empty(), outside.is_empty()) {
        (_, false) => (
            Verdict::Blocked,
            format!(
                "These engines read their models from outside {root}: {}. Set data_dir to the folder that holds the models folder on the GPU servers.",
                outside.join(", ")
            ),
        ),
        (false, true) => (
            Verdict::Ready,
            format!(
                "The engines read their models from {root}: {}.",
                inside.join(", ")
            ),
        ),
        (true, true) => (
            Verdict::Unknown,
            format!(
                "No engine volume points at a folder the console can read, so {root} cannot be compared yet. The first folder check after practice mode is off lists what is there."
            ),
        ),
    };
    Ok(Finding {
        id: "data_dir",
        label: "data_dir is the folder the engines read",
        verdict,
        detail,
    })
}

async fn uploads(console: &Console) -> Finding {
    let finding = |verdict, detail| Finding {
        id: "uploads",
        label: "Model uploads have a staging folder",
        verdict,
        detail,
    };
    let Some(folder) = &console.serving.upload_dir else {
        return finding(
            Verdict::Warning,
            "upload_dir is not set, so models can only come from Hugging Face. Set it under [clusterops.serving] to a folder with room for the largest model.".to_owned(),
        );
    };
    let probe = folder.join(format!(".ready-{}", Uuid::new_v4().simple()));
    let written = match tokio::fs::create_dir_all(folder).await {
        Ok(()) => tokio::fs::write(&probe, b"ok").await,
        Err(error) => Err(error),
    };
    match written {
        Ok(()) => {
            if let Err(error) = tokio::fs::remove_file(&probe).await {
                tracing::warn!(%error, "the readiness probe file could not be removed");
            }
            finding(
                Verdict::Ready,
                format!(
                    "{} exists and the studio can write to it.",
                    folder.display()
                ),
            )
        }
        Err(error) => finding(
            Verdict::Blocked,
            format!(
                "The studio cannot write to {}: {error}. Create it and give it to the studio's user.",
                folder.display()
            ),
        ),
    }
}

async fn token(console: &Console) -> Finding {
    let saved = models::hugging_face_token(console).await;
    Finding {
        id: "hf_token",
        label: "A Hugging Face token is saved for gated models",
        verdict: if saved {
            Verdict::Ready
        } else {
            Verdict::Warning
        },
        detail: if saved {
            "A token is saved under Settings, Connections. Downloads use it through a cluster secret.".to_owned()
        } else {
            "No token is saved, so only public models download. Save one under Settings, Connections, Hugging Face.".to_owned()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_image_names_the_way_registries_expect() {
        let pinned = image_name("ghcr.io/ayeed-xec/reva-helper:0.3.0@sha256:abc");
        assert_eq!(
            pinned.as_ref().map(|name| (
                name.registry.as_str(),
                name.repository.as_str(),
                name.reference.as_str()
            )),
            Some(("ghcr.io", "ayeed-xec/reva-helper", "sha256:abc"))
        );
        let hub = image_name("python:3.12-slim");
        assert_eq!(
            hub.as_ref().map(|name| (
                name.registry.as_str(),
                name.repository.as_str(),
                name.reference.as_str()
            )),
            Some((DOCKER_HUB, "library/python", "3.12-slim"))
        );
        let port = image_name("localhost:5000/helper");
        assert_eq!(
            port.as_ref().map(|name| name.reference.as_str()),
            Some("latest")
        );
    }

    #[test]
    fn reads_a_bearer_challenge() {
        assert_eq!(
            challenge(
                r#"Bearer realm="https://ghcr.io/token",service="ghcr.io",scope="repository:a/b:pull""#
            ),
            Some((
                "https://ghcr.io/token".to_owned(),
                Some("ghcr.io".to_owned())
            ))
        );
        assert_eq!(challenge("Basic realm=x"), None);
    }
}
