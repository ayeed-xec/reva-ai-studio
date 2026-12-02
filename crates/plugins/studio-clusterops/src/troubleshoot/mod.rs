mod explain;

use std::sync::Arc;

use axum::extract::{Path, Query};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_cluster::kubernetes::{Kind, ObjectRef};

pub(crate) use explain::{Diagnosis, Health, diagnose};

use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::{Deployment, Event, Pod};

const DEFAULT_LOG_LINES: u32 = 200;
const MOST_LOG_LINES: u32 = 2000;

#[derive(Debug, Serialize)]
pub(crate) struct ProgramRow {
    namespace: String,
    name: String,
    server: Option<String>,
    restarts: u32,
    #[serde(flatten)]
    diagnosis: Diagnosis,
}

#[derive(Debug, Serialize)]
pub(crate) struct ServiceRow {
    namespace: String,
    name: String,
    ready: u32,
    wanted: u32,
}

#[derive(Debug, Serialize)]
pub(crate) struct Programs {
    programs: Vec<ProgramRow>,
    services: Vec<ServiceRow>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ContainerView {
    name: String,
    ready: bool,
    restarts: u32,
    waiting_because: Option<String>,
    last_stop_because: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct EventView {
    warning: bool,
    reason: String,
    message: String,
    times: u32,
    at: Option<String>,
    explanation: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ProgramDetail {
    #[serde(flatten)]
    row: ProgramRow,
    containers: Vec<ContainerView>,
    events: Vec<EventView>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct LogQuery {
    container: Option<String>,
    lines: Option<u32>,
}

#[derive(Debug, Serialize)]
pub(crate) struct LogView {
    log: String,
}

pub(crate) async fn programs(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<Programs>, ConsoleFailure> {
    let mut programs = Vec::new();
    let mut services = Vec::new();
    for namespace in &console.watched_namespaces {
        let pods: Vec<Pod> = console
            .cluster
            .list(Kind::PODS, Some(namespace), &[])
            .await?;
        programs.extend(pods.iter().map(row));
        let deployments: Vec<Deployment> = console
            .cluster
            .list(Kind::DEPLOYMENTS, Some(namespace), &[])
            .await?;
        services.extend(deployments.into_iter().map(|deployment| ServiceRow {
            namespace: namespace.clone(),
            name: deployment.metadata.name,
            ready: deployment.status.ready_replicas,
            wanted: deployment.spec.replicas.unwrap_or(1),
        }));
    }
    programs.sort_by_key(|program| program.diagnosis.health == Health::Running);
    Ok(Json(Programs { programs, services }))
}

pub(crate) async fn program(
    Extension(console): Extension<Arc<Console>>,
    Path((namespace, name)): Path<(String, String)>,
) -> Result<Json<ProgramDetail>, ConsoleFailure> {
    let pod = watched_pod(&console, &namespace, &name).await?;
    let selector = format!(
        "involvedObject.kind=Pod,involvedObject.name={}",
        pod.metadata.name
    );
    let events: Vec<Event> = console
        .cluster
        .list(
            Kind::EVENTS,
            Some(&namespace),
            &[("fieldSelector", selector.as_str())],
        )
        .await?;
    Ok(Json(ProgramDetail {
        row: row(&pod),
        containers: pod
            .status
            .container_statuses
            .iter()
            .map(|status| ContainerView {
                name: status.name.clone(),
                ready: status.ready,
                restarts: status.restart_count,
                waiting_because: status
                    .state
                    .waiting
                    .as_ref()
                    .and_then(|waiting| waiting.reason.clone()),
                last_stop_because: status
                    .last_state
                    .terminated
                    .as_ref()
                    .and_then(|terminated| terminated.reason.clone()),
            })
            .collect(),
        events: events
            .into_iter()
            .map(|event| EventView {
                warning: event.kind == "Warning",
                explanation: explain::explain_event(&event.reason, &event.message),
                times: event.count.unwrap_or(1),
                at: event.last_timestamp.or(event.recorded_at),
                reason: event.reason,
                message: event.message,
            })
            .collect(),
    }))
}

pub(crate) async fn log(
    Extension(console): Extension<Arc<Console>>,
    Path((namespace, name)): Path<(String, String)>,
    Query(query): Query<LogQuery>,
) -> Result<Json<LogView>, ConsoleFailure> {
    let pod = watched_pod(&console, &namespace, &name).await?;
    let container = query
        .container
        .or_else(|| pod.spec.containers.first().map(|first| first.name.clone()));
    let lines = query
        .lines
        .unwrap_or(DEFAULT_LOG_LINES)
        .clamp(1, MOST_LOG_LINES);
    let log = console
        .cluster
        .logs(&namespace, &name, container.as_deref(), lines)
        .await?
        .ok_or_else(|| gone(&namespace, &name))?;
    Ok(Json(LogView { log }))
}

async fn watched_pod(
    console: &Console,
    namespace: &str,
    name: &str,
) -> Result<Pod, ConsoleFailure> {
    if !console.watches(namespace) {
        return Err(ConsoleFailure::NotWatched(namespace.to_owned()));
    }
    console
        .cluster
        .get(ObjectRef {
            kind: Kind::PODS,
            namespace: Some(namespace),
            name,
        })
        .await?
        .ok_or_else(|| gone(namespace, name))
}

fn gone(namespace: &str, name: &str) -> ConsoleFailure {
    ConsoleFailure::Missing(format!(
        "The program {name} in {namespace} is gone; it may have been replaced by a new copy. Reload the list."
    ))
}

fn row(pod: &Pod) -> ProgramRow {
    ProgramRow {
        namespace: pod.metadata.namespace.clone(),
        name: pod.metadata.name.clone(),
        server: pod.spec.node_name.clone(),
        restarts: pod.restarts(),
        diagnosis: diagnose(pod),
    }
}
