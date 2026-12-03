use serde_json::{Value, json};
use time::Duration;
use time::format_description::well_known::Rfc3339;

use crate::support::{NAMESPACE, TestResult, job, lab};

const HOST_ACCESS: [&str; 3] = ["hostNetwork", "hostPID", "hostIPC"];

fn escalations(value: &Value, path: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (key, inner) in fields {
                let here = format!("{path}.{key}");
                let escalates = match key.as_str() {
                    "privileged" | "allowPrivilegeEscalation" => inner != &Value::Bool(false),
                    "hostPath" => true,
                    "add" => path.ends_with(".capabilities"),
                    name => HOST_ACCESS.contains(&name) && inner != &Value::Bool(false),
                };
                if escalates {
                    found.push(here.clone());
                }
                escalations(inner, &here, found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                escalations(item, &format!("{path}[{index}]"), found);
            }
        }
        _ => {}
    }
}

#[tokio::test]
async fn every_job_spec_is_unprivileged_and_names_its_owner() -> TestResult {
    let lab = lab(0).await?;
    let researcher = lab.researcher().await?;
    let admin = lab.admin().await?;
    let now = lab.now();
    let window = lab
        .post(
            &researcher,
            "/windows",
            &json!({
                "starts_at": now.format(&Rfc3339)?,
                "ends_at": (now + Duration::hours(10)).format(&Rfc3339)?,
                "gpu_shares": 4,
                "reason": "Pre-train on all four GPU shares",
            }),
        )
        .await?;
    let window_id = window.body["id"].as_str().ok_or("no window id")?;
    lab.post(
        &admin,
        &format!("/window-requests/{window_id}/approve"),
        &Value::Null,
    )
    .await?;
    let small = lab.submitted(&researcher, &job("small", 1)).await?;
    lab.submitted(&researcher, &job("large", 4)).await?;
    lab.post(&researcher, &format!("/jobs/{small}/stop"), &Value::Null)
        .await?;
    lab.post(&researcher, &format!("/jobs/{small}/resume"), &Value::Null)
        .await?;

    let specs = lab.job_specs().await?;

    assert_eq!(specs.len(), 2);
    for spec in &specs {
        let mut found = Vec::new();
        escalations(spec, "job", &mut found);
        let pod = &spec["spec"]["template"]["spec"];
        let container = &pod["containers"][0]["securityContext"];
        assert_eq!(found, Vec::<String>::new());
        assert_eq!(spec["kind"], "Job");
        assert_eq!(spec["metadata"]["namespace"], NAMESPACE);
        assert_eq!(
            spec["metadata"]["labels"]["studio.reva.edu.in/user"],
            researcher.caller.user().as_uuid().to_string()
        );
        assert_eq!(
            pod["securityContext"],
            json!({
                "runAsNonRoot": true,
                "seccompProfile": { "type": "RuntimeDefault" },
                "fsGroup": 10001,
                "fsGroupChangePolicy": "OnRootMismatch"
            })
        );
        assert_eq!(pod["automountServiceAccountToken"], false);
        assert_eq!(pod["hostNetwork"], false);
        assert_eq!(container["privileged"], false);
        assert_eq!(container["allowPrivilegeEscalation"], false);
        assert_eq!(container["capabilities"]["drop"], json!(["ALL"]));
        assert_eq!(
            pod["volumes"],
            json!([{ "name": "checkpoints", "persistentVolumeClaim": { "claimName": "researcher-checkpoints" } }])
        );
        assert_eq!(spec["spec"]["activeDeadlineSeconds"], 8 * 3600);
    }
    Ok(())
}

#[test]
fn the_escalation_check_finds_each_kind_of_privilege() {
    let spec = json!({
        "spec": {
            "hostNetwork": true,
            "volumes": [{ "hostPath": { "path": "/" } }],
            "containers": [{
                "securityContext": {
                    "privileged": true,
                    "allowPrivilegeEscalation": true,
                    "capabilities": { "add": ["SYS_ADMIN"] },
                },
            }],
        },
    });
    let mut found = Vec::new();

    escalations(&spec, "job", &mut found);
    found.sort();

    assert_eq!(
        found,
        [
            "job.spec.containers[0].securityContext.allowPrivilegeEscalation",
            "job.spec.containers[0].securityContext.capabilities.add",
            "job.spec.containers[0].securityContext.privileged",
            "job.spec.hostNetwork",
            "job.spec.volumes[0].hostPath",
        ]
    );
}
