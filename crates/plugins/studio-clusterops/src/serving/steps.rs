use serde_json::{Value, json};
use studio_cluster::kubernetes::{ClusterError, Kind, ObjectRef};

use super::change::{Act, Wait};
use super::store::ChangeRow;
use super::view::finished_note;
use super::{NAMESPACE, Scene, engine};
use crate::actions::{self, Call, Object};
use crate::config::Console;

const CACHE_SERVERS: Kind =
    Kind::custom("production-stack.vllm.ai", "v1alpha1", "cacheservers", true);
const CACHE_WORKERS: &str = "maxGpuWorkers";
const LOST_GPU: &str = "No GPU context found";
const CACHE_LOG_LINES: u32 = 300;

pub(super) fn pending(wait: Wait, scene: &Scene, row: &ChangeRow) -> Option<String> {
    let engine = row.engine.as_str();
    let router = format!("{}-router", row.tier);
    let cache = format!("{}-cache", row.tier);
    let gone =
        || (!scene.running(engine).is_empty()).then(|| format!("Waiting for {engine} to stop."));
    match wait {
        Wait::Nothing => None,
        Wait::EngineGone => gone(),
        Wait::EngineSettled => match scene.runtime(engine).map(engine::replicas) {
            Some(0) | None => gone(),
            Some(_) => (!scene.ready(engine)).then(|| {
                format!("Waiting for {engine} to load its model. This takes 2-10 minutes.")
            }),
        },
        Wait::CacheReady => (!scene.ready(&cache))
            .then(|| format!("Waiting for the cache server {cache} to start again.")),
        Wait::OthersReady => {
            let waiting: Vec<&str> = scene
                .engines(&row.tier)
                .into_iter()
                .filter(|runtime| engine::name(runtime) != engine && engine::replicas(runtime) > 0)
                .map(engine::name)
                .filter(|name| !scene.ready(name))
                .collect();
            (!waiting.is_empty())
                .then(|| format!("Waiting for {} to start again.", waiting.join(", ")))
        }
        Wait::RouterReady => (!scene.ready(&router))
            .then(|| format!("Waiting for the router {router} to start again.")),
    }
}

pub(super) async fn perform(
    act: Act,
    console: &Console,
    scene: &Scene,
    row: &ChangeRow,
) -> Result<String, String> {
    let engine = row.engine.as_str();
    let (calls, done) = match act {
        Act::StopEngine => (
            vec![Call::Patch {
                target: object(Kind::VLLM_RUNTIMES, engine),
                patch: json!({ "spec": { "deploymentConfig": { "replicas": 0 } } }),
            }],
            format!("Asked {engine} to stop."),
        ),
        Act::LoadSettings => (
            vec![Call::Patch {
                target: object(Kind::VLLM_RUNTIMES, engine),
                patch: row.wanted.clone(),
            }],
            format!("Gave {engine} its new settings."),
        ),
        Act::CreateEngine => (
            vec![Call::Create {
                kind: Kind::VLLM_RUNTIMES,
                namespace: Some(NAMESPACE.to_owned()),
                body: row.wanted.clone(),
            }],
            format!("Created {engine}."),
        ),
        Act::DeleteEngine => (
            vec![delete(Kind::VLLM_RUNTIMES, engine, None)],
            format!("Deleted {engine}."),
        ),
        Act::RecreateEngine => (
            vec![
                delete(Kind::DEPLOYMENTS, engine, None),
                delete(Kind::SERVICES, engine, None),
            ],
            format!(
                "Removed the program and address of {engine}; the serving add-on makes them again."
            ),
        ),
        Act::RestartCache => restart_cache(console, scene, row).await?,
        Act::RestartOtherEngines => restart_others(scene, row),
        Act::RestartRouter => restart(scene, &format!("{}-router", row.tier), "router")?,
        Act::Check => return check(console, scene, row).await,
    };
    for call in &calls {
        actions::send(console, call)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(done)
}

fn object(kind: Kind, name: &str) -> Object {
    Object {
        kind,
        namespace: Some(NAMESPACE.to_owned()),
        name: name.to_owned(),
    }
}

fn delete(kind: Kind, name: &str, uid: Option<String>) -> Call {
    Call::Delete {
        target: object(kind, name),
        uid,
        grace_seconds: None,
    }
}

fn delete_pods(scene: &Scene, deployment: &str) -> Vec<Call> {
    scene
        .running(deployment)
        .into_iter()
        .map(|pod| {
            delete(
                Kind::PODS,
                &pod.metadata.name,
                Some(pod.metadata.uid.clone()).filter(|uid| !uid.is_empty()),
            )
        })
        .collect()
}

fn restart(scene: &Scene, deployment: &str, role: &str) -> Result<(Vec<Call>, String), String> {
    let calls = delete_pods(scene, deployment);
    if calls.is_empty() {
        return Err(format!(
            "there is no running {role} {deployment}; start it from the Fix a problem page"
        ));
    }
    Ok((calls, format!("Restarted the {role} {deployment}.")))
}

async fn restart_cache(
    console: &Console,
    scene: &Scene,
    row: &ChangeRow,
) -> Result<(Vec<Call>, String), String> {
    let (mut calls, done) = restart(scene, &format!("{}-cache", row.tier), "cache server")?;
    let workers = cache_workers(console, &row.tier, scene.engines(&row.tier).len())
        .await
        .map_err(|error| error.to_string())?;
    if let Some(call) = workers {
        calls.insert(0, call);
    }
    Ok((calls, done))
}

fn restart_others(scene: &Scene, row: &ChangeRow) -> (Vec<Call>, String) {
    let others: Vec<&str> = scene
        .engines(&row.tier)
        .into_iter()
        .map(engine::name)
        .filter(|name| *name != row.engine)
        .collect();
    let calls = others
        .iter()
        .flat_map(|name| delete_pods(scene, name))
        .collect();
    let done = if others.is_empty() {
        "No other engine runs on this tier.".to_owned()
    } else {
        format!("Restarted {}.", others.join(", "))
    };
    (calls, done)
}

async fn cache_workers(
    console: &Console,
    tier: &str,
    engines: usize,
) -> Result<Option<Call>, ClusterError> {
    let name = format!("{tier}-cache");
    let Some(server) = console
        .cluster
        .get::<Value>(ObjectRef {
            kind: CACHE_SERVERS,
            namespace: Some(NAMESPACE),
            name: &name,
        })
        .await?
    else {
        return Ok(None);
    };
    let Some(keys) = locate(&server["spec"], CACHE_WORKERS) else {
        return Ok(None);
    };
    if server["spec"].pointer(&format!("/{}", keys.join("/"))) == Some(&json!(engines)) {
        return Ok(None);
    }
    let patch = keys
        .iter()
        .rev()
        .fold(json!(engines), |inner, key| json!({ key.as_str(): inner }));
    Ok(Some(Call::Patch {
        target: object(CACHE_SERVERS, &name),
        patch: json!({ "spec": patch }),
    }))
}

fn locate(value: &Value, key: &str) -> Option<Vec<String>> {
    let fields = value.as_object()?;
    if fields.contains_key(key) {
        return Some(vec![key.to_owned()]);
    }
    fields.iter().find_map(|(name, inner)| {
        locate(inner, key).map(|mut path| {
            path.insert(0, name.clone());
            path
        })
    })
}

async fn check(console: &Console, scene: &Scene, row: &ChangeRow) -> Result<String, String> {
    let cache = format!("{}-cache", row.tier);
    if let Some(pod) = scene.running(&cache).first() {
        let log = console
            .cluster
            .logs(NAMESPACE, &pod.metadata.name, None, CACHE_LOG_LINES)
            .await
            .map_err(|error| error.to_string())?
            .unwrap_or_default();
        if log.contains(LOST_GPU) {
            return Err(format!(
                "the cache server {cache} lost track of the GPUs (its log says \"{LOST_GPU}\"). Restart the cache server, then the engines, then the router with the Restart buttons on this page, and press Continue to check again"
            ));
        }
    }
    Ok(finished_note(row))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_setting_however_deep_it_is_kept() {
        let spec = json!({ "lmcache": { "server": { "maxGpuWorkers": 1 } }, "port": 81 });

        assert_eq!(
            locate(&spec, "maxGpuWorkers"),
            Some(vec![
                "lmcache".to_owned(),
                "server".to_owned(),
                "maxGpuWorkers".to_owned()
            ])
        );
        assert_eq!(locate(&spec, "transferMode"), None);
    }
}
