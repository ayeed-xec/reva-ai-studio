mod actions;
mod template;

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::State;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_cluster::kubernetes::{ClusterError, Kind, ObjectRef};
use studio_plugin::PluginState;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub(crate) use actions::{edit_settings, edit_template, restart, stop};

use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::nodes::gpu_label;
use crate::objects::Pod;
use crate::troubleshoot::{Health, diagnose};

pub(crate) const NAMESPACE: &str = "reva-finetune";
pub(crate) const SETTINGS_MAP: &str = "finetune-config";
pub(crate) const TEMPLATE_MAP: &str = "finetune-pod-template";
pub(crate) const PREEMPT_KEY: &str = "preempt_inference";
pub(crate) const HOME_PREFIX: &str = "finetune-home-";
const POD_PREFIX: &str = "aidaptiv-";
const TEMPLATE_KEY: &str = "pod.yaml";
const SECONDS_PER_MINUTE: i64 = 60;
const SECONDS_PER_HOUR: i64 = 3600;
const SECONDS_PER_DAY: i64 = 86_400;

#[derive(Debug, Deserialize)]
struct ConfigMap {
    #[serde(default)]
    data: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Session {
    user: String,
    state: &'static str,
    health: Health,
    gpu_shares: u32,
    gpu_label: Option<String>,
    started_at: Option<String>,
    age: Option<String>,
    home_folder: Option<String>,
    server: Option<String>,
    connect_command: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct Connect {
    host: String,
    port: u16,
    steps: [&'static str; 4],
}

#[derive(Debug, Serialize)]
pub(crate) struct SessionList {
    sessions: Vec<Session>,
    connect: Connect,
}

#[derive(Debug, Serialize)]
pub(crate) struct Setting {
    name: String,
    value: String,
    can_change: bool,
    high_risk: bool,
    note: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub(crate) struct SessionSettings {
    settings: Vec<Setting>,
    template: Option<String>,
    template_note: &'static str,
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<SessionList>, ConsoleFailure> {
    let pods: Vec<Pod> = console
        .cluster
        .list(Kind::PODS, Some(NAMESPACE), &[])
        .await?;
    let now = state.clock.now();
    let sessions = pods
        .iter()
        .filter(|pod| pod.metadata.name.starts_with(POD_PREFIX) && !pod.is_finished())
        .map(|pod| session(&console, pod, now))
        .collect();
    Ok(Json(SessionList {
        sessions,
        connect: Connect {
            host: console.session_host.clone(),
            port: console.session_port,
            steps: [
                "Give the researcher the address and port shown here.",
                "They connect with: ssh YOUR-USERNAME@ADDRESS -p PORT, using their own Rancher username.",
                "When asked for a password they type their own Rancher access key. It is their password, so nobody else needs it and it is never shown here.",
                "If they have no key yet, point them to Account & API Keys in Rancher, or follow the runbook Help a person create their access key.",
            ],
        },
    }))
}

pub(crate) async fn settings(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<SessionSettings>, ConsoleFailure> {
    let config = read_map(&console, SETTINGS_MAP).await?;
    let template = read_map(&console, TEMPLATE_MAP).await?;
    Ok(Json(SessionSettings {
        settings: config
            .unwrap_or_default()
            .into_iter()
            .map(|(name, value)| Setting {
                can_change: true,
                high_risk: name == PREEMPT_KEY,
                note: setting_note(&name, &value),
                name,
                value,
            })
            .collect(),
        template: template.and_then(|data| data.get(TEMPLATE_KEY).cloned()),
        template_note: "Only the CPU, memory and GPU share numbers may change. The image, command, volumes, privileged setting and the ${...} placeholders are fixed. Changing the template is high risk: a wrong number can stop every new session from starting.",
    }))
}

async fn read_map(
    console: &Console,
    name: &str,
) -> Result<Option<BTreeMap<String, String>>, ClusterError> {
    Ok(console
        .cluster
        .get::<ConfigMap>(ObjectRef {
            kind: Kind::CONFIG_MAPS,
            namespace: Some(NAMESPACE),
            name,
        })
        .await?
        .map(|map| map.data))
}

fn session(console: &Console, pod: &Pod, now: OffsetDateTime) -> Session {
    let user = pod
        .metadata
        .name
        .strip_prefix(POD_PREFIX)
        .unwrap_or(&pod.metadata.name)
        .to_owned();
    let health = diagnose(pod).health;
    let resource = console
        .gpu_resources
        .iter()
        .find(|resource| pod.wants(resource) > 0);
    Session {
        connect_command: format!(
            "ssh {user}@{} -p {}",
            console.session_host, console.session_port
        ),
        user,
        state: state_words(health),
        health,
        gpu_shares: resource.map_or(0, |resource| pod.wants(resource)),
        gpu_label: resource.map(|resource| gpu_label(resource)),
        started_at: pod.metadata.creation_timestamp.clone(),
        age: pod
            .metadata
            .creation_timestamp
            .as_deref()
            .and_then(|started| age_words(started, now)),
        home_folder: home_volume(pod).map(str::to_owned),
        server: pod.spec.node_name.clone(),
    }
}

pub(crate) fn home_volume(pod: &Pod) -> Option<&str> {
    pod.claims().find(|claim| claim.starts_with(HOME_PREFIX))
}

fn state_words(health: Health) -> &'static str {
    match health {
        Health::Running => "Ready to connect",
        Health::Starting => "Starting up",
        Health::Waiting => "Waiting for a free GPU share",
        Health::Crashing => "Keeps stopping",
        Health::CannotStart => "Cannot start",
        Health::Finished => "Finished",
        Health::Failed => "Stopped with an error",
    }
}

fn setting_note(name: &str, value: &str) -> Option<&'static str> {
    (name == PREEMPT_KEY).then(|| {
        if value == "true" {
            "New sessions may take GPU shares from running models, which pauses them for students and researchers."
        } else {
            "When every GPU share is busy, a new session is refused. Turning this on can pause the models people are using."
        }
    })
}

fn age_words(started: &str, now: OffsetDateTime) -> Option<String> {
    let seconds = (now - OffsetDateTime::parse(started, &Rfc3339).ok()?).whole_seconds();
    let (count, unit) = if seconds >= SECONDS_PER_DAY {
        (seconds / SECONDS_PER_DAY, "day")
    } else if seconds >= SECONDS_PER_HOUR {
        (seconds / SECONDS_PER_HOUR, "hour")
    } else {
        ((seconds / SECONDS_PER_MINUTE).max(1), "minute")
    };
    Some(format!(
        "{count} {unit}{}",
        if count == 1 { "" } else { "s" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_a_session_has_run_in_whole_units() -> Result<(), time::error::ComponentRange> {
        let now = OffsetDateTime::from_unix_timestamp(1_796_115_600)?;

        assert_eq!(
            age_words("2026-12-01T08:00:00Z", now).as_deref(),
            Some("1 hour")
        );
        assert_eq!(
            age_words("2026-11-29T09:00:00Z", now).as_deref(),
            Some("2 days")
        );
        assert_eq!(
            age_words("2026-12-01T08:59:50Z", now).as_deref(),
            Some("1 minute")
        );
        assert_eq!(age_words("yesterday", now), None);
        Ok(())
    }
}
