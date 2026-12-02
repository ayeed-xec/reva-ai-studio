use std::collections::BTreeMap;

use serde_json::{Value, json};
use studio_cluster::kubernetes::{ClusterError, Kind, ObjectRef};

use super::template::{changed_lines, check_template_edit, restart_copy};
use super::{
    NAMESPACE, POD_PREFIX, PREEMPT_KEY, SETTINGS_MAP, TEMPLATE_KEY, TEMPLATE_MAP, home_volume,
    setting_note,
};
use crate::actions::{Call, Draft, Object, Refusal};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::Pod;

const LONGEST_VALUE: usize = 200;

struct Found {
    pod: Pod,
    raw: Value,
    name: String,
}

async fn find(console: &Console, user: &str) -> Result<Found, ConsoleFailure> {
    let name = format!("{POD_PREFIX}{user}");
    let raw: Value = console
        .cluster
        .get(ObjectRef {
            kind: Kind::PODS,
            namespace: Some(NAMESPACE),
            name: &name,
        })
        .await?
        .ok_or_else(|| {
            ConsoleFailure::Missing(format!(
                "{user} has no fine-tuning session running. Reload Fine-tuning sessions to see the current list."
            ))
        })?;
    let pod: Pod = serde_json::from_value(raw.clone()).map_err(|error| {
        ClusterError::Invalid(format!(
            "The cluster's answer about the session of {user} could not be read: {error}"
        ))
    })?;
    Ok(Found { pod, raw, name })
}

fn session_state(found: &Found) -> Value {
    json!({
        "session": found.name,
        "uid": found.pod.metadata.uid,
        "status": found.pod.status.phase,
        "home_folder": home_volume(&found.pod),
    })
}

fn pod_object(found: &Found) -> Object {
    Object {
        kind: Kind::PODS,
        namespace: Some(NAMESPACE.to_owned()),
        name: found.name.clone(),
    }
}

fn kept_files(found: &Found) -> String {
    home_volume(&found.pod).map_or_else(
        || "Files saved in their home folder are kept.".to_owned(),
        |volume| format!("Files saved in their home folder ({volume}) are kept."),
    )
}

pub(crate) async fn stop(
    console: &Console,
    user: &str,
    force: bool,
) -> Result<Draft, ConsoleFailure> {
    let found = find(console, user).await?;
    let mut impact = vec![
        format!(
            "The session of {user} ends now. Anything running in it stops and work that was not saved is lost."
        ),
        kept_files(&found),
        "They can start a new session afterwards.".to_owned(),
    ];
    if force {
        impact.push(
            "A forced stop skips the normal shutdown wait. Use it only for a session that is stuck."
                .to_owned(),
        );
    }
    Ok(Draft::guarded(
        if force {
            format!("Force-stop the session of {user}")
        } else {
            format!("Stop the session of {user}")
        },
        impact,
        session_state(&found),
        json!({ "session": null }),
        vec![Call::Delete {
            uid: Some(found.pod.metadata.uid.clone()).filter(|uid| !uid.is_empty()),
            target: pod_object(&found),
            grace_seconds: force.then_some(0),
        }],
    ))
}

pub(crate) async fn restart(console: &Console, user: &str) -> Result<Draft, ConsoleFailure> {
    let found = find(console, user).await?;
    let target = pod_object(&found);
    Ok(Draft::guarded(
        format!("Restart the session of {user}"),
        vec![
            format!("The session of {user} stops and starts again with the same settings. Work that was not saved is lost."),
            kept_files(&found),
            "It starts when a GPU share is free. If another session or a model has taken the share, it waits.".to_owned(),
            "A restart does not pick up changed session settings. For that, follow the runbook Restart a session with new settings.".to_owned(),
        ],
        session_state(&found),
        json!({ "session": found.name, "uid": null, "status": "starting again" }),
        vec![
            Call::Delete {
                uid: Some(found.pod.metadata.uid.clone()).filter(|uid| !uid.is_empty()),
                target: target.clone(),
                grace_seconds: None,
            },
            Call::WaitUntilGone { target },
            Call::Create {
                kind: Kind::PODS,
                namespace: Some(NAMESPACE.to_owned()),
                body: restart_copy(&found.raw),
            },
        ],
    ))
}

async fn config_map(
    console: &Console,
    name: &str,
) -> Result<BTreeMap<String, String>, ConsoleFailure> {
    super::read_map(console, name).await?.ok_or_else(|| {
        ConsoleFailure::Missing(format!(
            "The cluster has no settings named {name} in the fine-tuning space. Check that fine-tuning is installed."
        ))
    })
}

fn patch_map(name: &str, data: &Value) -> Call {
    Call::Patch {
        target: Object {
            kind: Kind::CONFIG_MAPS,
            namespace: Some(NAMESPACE.to_owned()),
            name: name.to_owned(),
        },
        patch: json!({ "data": data }),
    }
}

pub(crate) async fn edit_settings(
    console: &Console,
    changes: &BTreeMap<String, String>,
) -> Result<Draft, ConsoleFailure> {
    let current = config_map(console, SETTINGS_MAP).await?;
    let mut now = BTreeMap::new();
    let mut next = BTreeMap::new();
    let mut impact = Vec::new();
    for (key, value) in changes {
        let value = value.trim();
        let Some(old) = current.get(key) else {
            return Err(Refusal::Invalid(format!(
                "There is no session setting called {key}. Reload Fine-tuning sessions to see the settings."
            ))
            .into());
        };
        if value.chars().count() > LONGEST_VALUE || value.chars().any(char::is_control) {
            return Err(Refusal::Invalid(format!(
                "The value for {key} must be on one line, up to {LONGEST_VALUE} characters."
            ))
            .into());
        }
        if key == PREEMPT_KEY && !["true", "false"].contains(&value) {
            return Err(Refusal::Invalid(format!("{key} must be true or false.")).into());
        }
        if old == value {
            continue;
        }
        impact.push(format!("{key}: {old} becomes {value}."));
        impact.extend(setting_note(key, value).map(str::to_owned));
        now.insert(key.clone(), old.clone());
        next.insert(key.clone(), value.to_owned());
    }
    if next.is_empty() {
        return Err(Refusal::NothingToChange(
            "These settings already have the values you entered.".to_owned(),
        )
        .into());
    }
    impact.push(
        "New sessions use the new values. Sessions that are running are not changed.".to_owned(),
    );
    Ok(Draft::guarded(
        "Change the fine-tuning session settings".to_owned(),
        impact,
        json!({ "settings": now }),
        json!({ "settings": next }),
        vec![patch_map(SETTINGS_MAP, &json!(next))],
    ))
}

pub(crate) async fn edit_template(
    console: &Console,
    pod_yaml: &str,
) -> Result<Draft, ConsoleFailure> {
    let current = config_map(console, TEMPLATE_MAP).await?;
    let old = current.get(TEMPLATE_KEY).ok_or_else(|| {
        ConsoleFailure::Missing(format!(
            "The session template has no {TEMPLATE_KEY} entry. Check it in Rancher."
        ))
    })?;
    if old == pod_yaml {
        return Err(
            Refusal::NothingToChange("The template already reads like this.".to_owned()).into(),
        );
    }
    check_template_edit(old, pod_yaml).map_err(Refusal::Invalid)?;
    let mut impact =
        vec!["Every new session gets these CPU, memory and GPU share numbers.".to_owned()];
    impact.extend(changed_lines(old, pod_yaml));
    impact.push("Sessions that are running keep their old numbers until they are restarted with the runbook Restart a session with new settings.".to_owned());
    impact.push("This changes the live cluster only. If the template also lives in the studio's cluster files, change it there too, or the next apply of the old file undoes this change.".to_owned());
    impact.push("A wrong number can stop every new session from starting.".to_owned());
    Ok(Draft::guarded(
        "Change the session template".to_owned(),
        impact,
        json!({ "template": old }),
        json!({ "template": pod_yaml }),
        vec![patch_map(TEMPLATE_MAP, &json!({ TEMPLATE_KEY: pod_yaml }))],
    ))
}
