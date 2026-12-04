use std::sync::Arc;

use axum::extract::Path;
use axum::{Extension, Json};
use serde::Serialize;
use serde_json::{Value, json};
use studio_cluster::kubernetes::{Kind, ObjectRef, ServiceRef};

use super::NAMESPACE;
use crate::actions::{Call, Draft, Refusal};
use crate::config::Console;
use crate::error::ConsoleFailure;

const SHARED_SOURCES: [&str; 3] = ["hostPath", "local", "nfs"];

#[derive(Debug, Serialize)]
pub(crate) struct Answers {
    tier: String,
    reached: bool,
    models: Vec<String>,
    message: String,
}

pub(crate) async fn answers(
    Extension(console): Extension<Arc<Console>>,
    Path(tier): Path<String>,
) -> Result<Json<Answers>, ConsoleFailure> {
    if !console.serving.tiers.contains(&tier) {
        return Err(ConsoleFailure::Missing(format!(
            "There is no serving tier named {tier}."
        )));
    }
    let services: Vec<Value> = console
        .cluster
        .list(Kind::SERVICES, Some(NAMESPACE), &[])
        .await?;
    let prefix = format!("{tier}-router");
    let Some(router) = services.iter().find_map(|service| {
        let name = service["metadata"]["name"].as_str()?;
        let port = service["spec"]["ports"][0]["port"].as_u64()?;
        name.starts_with(&prefix)
            .then(|| format!("{NAMESPACE}/{name}:{port}"))
    }) else {
        return Ok(Json(Answers {
            tier,
            reached: false,
            models: Vec::new(),
            message: format!(
                "No router service starting with {prefix} was found in {NAMESPACE}. Check the tier on the Model serving page."
            ),
        }));
    };
    let service: ServiceRef = router.parse()?;
    let listed = console
        .cluster
        .service_get::<Value>(&service, "/v1/models")
        .await;
    Ok(Json(match listed {
        Ok(listed) => {
            let models: Vec<String> = listed["data"]
                .as_array()
                .map(|data| {
                    data.iter()
                        .filter_map(|model| model["id"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            Answers {
                message: if models.is_empty() {
                    format!(
                        "The {tier} router answered but lists no model yet. An engine may still be loading."
                    )
                } else {
                    format!("The {tier} router lists {}.", models.join(", "))
                },
                tier,
                reached: true,
                models,
            }
        }
        Err(error) => Answers {
            message: format!(
                "The {tier} router did not answer: {error}. It may still be restarting; try again in a minute."
            ),
            tier,
            reached: false,
            models: Vec::new(),
        },
    }))
}

pub(crate) async fn add_volume(
    console: &Console,
    engine: &str,
    copy_from: &str,
) -> Result<Draft, ConsoleFailure> {
    let claim = |name| ObjectRef {
        kind: Kind::PERSISTENT_VOLUME_CLAIMS,
        namespace: Some(NAMESPACE),
        name,
    };
    if console.cluster.get::<Value>(claim(engine)).await?.is_some() {
        return Err(Refusal::NothingToChange(format!(
            "There is already a model volume named {engine}, so the new engine can use it as it is."
        ))
        .into());
    }
    let (source, volume) = shared_source(console, copy_from).await?;
    if console
        .cluster
        .get::<Value>(ObjectRef {
            kind: Kind::PERSISTENT_VOLUMES,
            namespace: None,
            name: engine,
        })
        .await?
        .is_some()
    {
        return Err(Refusal::NotAllowed(format!(
            "A cluster volume named {engine} already exists without a claim in {NAMESPACE}. Remove it on Storage or pick another engine name."
        ))
        .into());
    }
    let mut spec = volume["spec"].clone();
    spec["claimRef"] = json!({ "namespace": NAMESPACE, "name": engine });
    spec["persistentVolumeReclaimPolicy"] = json!("Retain");
    let new_volume = json!({
        "apiVersion": "v1",
        "kind": "PersistentVolume",
        "metadata": { "name": engine, "labels": volume["metadata"]["labels"] },
        "spec": spec,
    });
    let source_spec = &source["spec"];
    let new_claim = json!({
        "apiVersion": "v1",
        "kind": "PersistentVolumeClaim",
        "metadata": { "name": engine, "namespace": NAMESPACE, "labels": source["metadata"]["labels"] },
        "spec": {
            "accessModes": source_spec["accessModes"],
            "resources": source_spec["resources"],
            "storageClassName": source_spec["storageClassName"],
            "volumeMode": source_spec["volumeMode"],
            "volumeName": engine,
        },
    });
    let place = SHARED_SOURCES
        .iter()
        .find_map(|kind| volume["spec"][*kind]["path"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "the shared models folder".to_owned());
    Ok(Draft::guarded(
        format!("Add the model volume {engine}, like {copy_from}"),
        vec![
            format!(
                "Creates the volume and claim {engine} in {NAMESPACE}, pointing at the same place as {copy_from} ({place}). No files are copied or changed."
            ),
            "A new engine reads its model through a volume with its own name; once this is bound, add the engine.".to_owned(),
            "The volume keeps the files if it is ever deleted.".to_owned(),
        ],
        json!({}),
        json!({ "volume": new_volume, "claim": new_claim }),
        vec![
            Call::Create {
                kind: Kind::PERSISTENT_VOLUMES,
                namespace: None,
                body: new_volume.clone(),
            },
            Call::Create {
                kind: Kind::PERSISTENT_VOLUME_CLAIMS,
                namespace: Some(NAMESPACE.to_owned()),
                body: new_claim.clone(),
            },
        ],
    ))
}

async fn shared_source(
    console: &Console,
    copy_from: &str,
) -> Result<(Value, Value), ConsoleFailure> {
    let source = console
        .cluster
        .get::<Value>(ObjectRef {
            kind: Kind::PERSISTENT_VOLUME_CLAIMS,
            namespace: Some(NAMESPACE),
            name: copy_from,
        })
        .await?
        .ok_or_else(|| {
            ConsoleFailure::Missing(format!(
                "There is no model volume named {copy_from}. Pick an engine whose volume has its own name."
            ))
        })?;
    let volume_name = source["spec"]["volumeName"].as_str().unwrap_or_default();
    let volume = if volume_name.is_empty() {
        None
    } else {
        console
            .cluster
            .get::<Value>(ObjectRef {
                kind: Kind::PERSISTENT_VOLUMES,
                namespace: None,
                name: volume_name,
            })
            .await?
    };
    let Some(volume) = volume.filter(|volume| {
        SHARED_SOURCES
            .iter()
            .any(|source| volume["spec"].get(*source).is_some())
    }) else {
        return Err(Refusal::NotAllowed(format!(
            "The volume of {copy_from} keeps its own copy of the files rather than pointing at the shared models folder, so a copy of it would be empty. Follow the runbook Add storage for a new model engine instead."
        ))
        .into());
    };
    Ok((source, volume))
}
