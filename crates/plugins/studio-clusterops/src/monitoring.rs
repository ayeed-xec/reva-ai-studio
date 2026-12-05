use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use studio_cluster::kubernetes::ClusterError;

use crate::config::Console;
use crate::error::ConsoleFailure;

const FIRING_ALERTS: &str = "/api/v2/alerts?active=true&silenced=false&inhibited=false";
const ACTIVE_TARGETS: &str = "/api/v1/targets?state=active";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FiringAlert {
    #[serde(default)]
    labels: HashMap<String, String>,
    #[serde(default)]
    annotations: HashMap<String, String>,
    starts_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Targets {
    data: TargetData,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TargetData {
    #[serde(default)]
    active_targets: Vec<Target>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    #[serde(default)]
    scrape_pool: String,
    #[serde(default)]
    health: String,
    #[serde(default)]
    last_error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertView {
    pub name: String,
    pub severity: Option<String>,
    pub summary: Option<String>,
    pub since: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct AlertList {
    alerts: Vec<AlertView>,
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct Check {
    source: String,
    answering: u32,
    silent: u32,
    last_error: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct CheckList {
    checks: Vec<Check>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Links {
    grafana: String,
    prometheus: String,
    alertmanager: String,
}

pub async fn firing_alerts(console: &Console) -> Result<Vec<AlertView>, ClusterError> {
    let firing: Vec<FiringAlert> = console
        .cluster
        .service_get(&console.alertmanager, FIRING_ALERTS)
        .await?;
    Ok(firing
        .into_iter()
        .map(|mut alert| AlertView {
            name: alert.labels.remove("alertname").unwrap_or_default(),
            severity: alert.labels.remove("severity"),
            summary: ["summary", "description", "message"]
                .into_iter()
                .find_map(|key| alert.annotations.remove(key)),
            since: alert.starts_at,
        })
        .collect())
}

pub(crate) async fn alerts(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<AlertList>, ConsoleFailure> {
    Ok(Json(AlertList {
        alerts: firing_alerts(&console).await?,
    }))
}

pub(crate) async fn checks(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<CheckList>, ConsoleFailure> {
    let targets: Targets = console
        .cluster
        .service_get(&console.prometheus, ACTIVE_TARGETS)
        .await?;
    let mut by_source: BTreeMap<String, Check> = BTreeMap::new();
    for target in targets.data.active_targets {
        let check = by_source
            .entry(target.scrape_pool.clone())
            .or_insert_with(|| Check {
                source: target.scrape_pool.clone(),
                ..Check::default()
            });
        if target.health == "up" {
            check.answering = check.answering.saturating_add(1);
        } else {
            check.silent = check.silent.saturating_add(1);
            if !target.last_error.is_empty() {
                check.last_error = Some(target.last_error);
            }
        }
    }
    let mut checks: Vec<Check> = by_source.into_values().collect();
    checks.sort_by_key(|check| check.silent == 0);
    Ok(Json(CheckList { checks }))
}

pub(crate) async fn links(Extension(console): Extension<Arc<Console>>) -> Json<Links> {
    let root = console.cluster.root();
    Json(Links {
        grafana: console.grafana_url.to_string(),
        prometheus: console.prometheus.proxy_url(root),
        alertmanager: console.alertmanager.proxy_url(root),
    })
}
