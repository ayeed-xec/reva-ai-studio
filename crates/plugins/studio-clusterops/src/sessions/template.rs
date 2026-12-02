use serde_json::{Value, json};

const PLACEHOLDER: &str = "${";
const TOKEN_VOLUME: &str = "kube-api-access-";
const EDITABLE_KEYS: [&str; 2] = ["cpu", "memory"];
const EDITABLE_PREFIX: &str = "nvidia.com/";

fn key_of(line: &str) -> &str {
    line.trim_start()
        .split(':')
        .next()
        .unwrap_or_default()
        .trim_matches(['"', '\''])
}

pub(crate) fn check_template_edit(old: &str, new: &str) -> Result<(), String> {
    let (before, after): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    if before.len() != after.len() {
        return Err(
            "Do not add or remove lines. Only the numbers for CPU, memory and GPU shares may change."
                .to_owned(),
        );
    }
    for (number, (was, now)) in before.iter().zip(&after).enumerate() {
        if was == now {
            continue;
        }
        let key = key_of(was);
        let allowed = EDITABLE_KEYS.contains(&key) || key.starts_with(EDITABLE_PREFIX);
        if !allowed || key_of(now) != key {
            return Err(format!(
                "Line {} changes something other than CPU, memory or GPU share numbers. The image, command, volumes and privileged setting are fixed.",
                number.saturating_add(1)
            ));
        }
        if was.contains(PLACEHOLDER) || now.contains(PLACEHOLDER) {
            return Err(format!(
                "Line {} holds a ${{...}} placeholder, which must stay as it is.",
                number.saturating_add(1)
            ));
        }
    }
    Ok(())
}

pub(crate) fn changed_lines(old: &str, new: &str) -> Vec<String> {
    old.lines()
        .zip(new.lines())
        .filter(|(was, now)| was != now)
        .map(|(was, now)| format!("{} -> {}", was.trim(), now.trim()))
        .collect()
}

pub(crate) fn restart_copy(pod: &Value) -> Value {
    let mut spec = pod["spec"].clone();
    if let Some(fields) = spec.as_object_mut() {
        fields.remove("nodeName");
        fields.remove("priority");
    }
    if let Some(volumes) = spec["volumes"].as_array_mut() {
        volumes.retain(|volume| !is_token_volume(&volume["name"]));
    }
    for group in ["containers", "initContainers"] {
        for container in spec[group].as_array_mut().into_iter().flatten() {
            if let Some(mounts) = container["volumeMounts"].as_array_mut() {
                mounts.retain(|mount| !is_token_volume(&mount["name"]));
            }
        }
    }
    json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": {
            "name": pod["metadata"]["name"],
            "namespace": pod["metadata"]["namespace"],
            "labels": pod["metadata"]["labels"],
        },
        "spec": spec,
    })
}

fn is_token_volume(name: &Value) -> bool {
    name.as_str()
        .is_some_and(|name| name.starts_with(TOKEN_VOLUME))
}

#[cfg(test)]
mod tests {
    use super::*;

    const POD_YAML: &str = "image: aidaptiv:1\nresources:\n  limits:\n    cpu: \"16\"\n    memory: 96Gi\n    nvidia.com/mig-2g.48gb: 1\nuser: ${USER_ID}\nprivileged: true";

    #[test]
    fn allows_changing_the_numbers_for_cpu_memory_and_gpu_shares() {
        let new = POD_YAML
            .replace("\"16\"", "\"24\"")
            .replace("96Gi", "128Gi")
            .replace("mig-2g.48gb: 1", "mig-2g.48gb: 2");

        assert_eq!(check_template_edit(POD_YAML, &new), Ok(()));
        assert_eq!(changed_lines(POD_YAML, &new).len(), 3);
    }

    #[test]
    fn refuses_changes_to_the_image_privileges_and_placeholders() {
        for new in [
            POD_YAML.replace("aidaptiv:1", "aidaptiv:2"),
            POD_YAML.replace("privileged: true", "privileged: false"),
            POD_YAML.replace("${USER_ID}", "someone"),
            format!("{POD_YAML}\nextra: 1"),
        ] {
            assert!(check_template_edit(POD_YAML, &new).is_err(), "{new}");
        }
    }

    #[test]
    fn a_restart_copy_drops_what_the_cluster_fills_in_itself() {
        let pod = json!({
            "metadata": { "name": "aidaptiv-priya", "namespace": "reva-finetune", "uid": "u1", "labels": { "a": "b" } },
            "spec": {
                "nodeName": "worker-1",
                "priority": 0,
                "volumes": [
                    { "name": "home", "persistentVolumeClaim": { "claimName": "finetune-home-u-1" } },
                    { "name": "kube-api-access-x7k2p", "projected": {} },
                ],
                "containers": [{ "name": "main", "volumeMounts": [{ "name": "home" }, { "name": "kube-api-access-x7k2p" }] }],
            },
            "status": { "phase": "Running" },
        });

        let copy = restart_copy(&pod);

        assert_eq!(copy["metadata"]["uid"], Value::Null);
        assert_eq!(copy["status"], Value::Null);
        assert_eq!(copy["spec"]["nodeName"], Value::Null);
        assert_eq!(copy["spec"]["priority"], Value::Null);
        assert_eq!(copy["spec"]["volumes"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            copy["spec"]["containers"][0]["volumeMounts"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(copy["metadata"]["labels"], json!({ "a": "b" }));
    }
}
