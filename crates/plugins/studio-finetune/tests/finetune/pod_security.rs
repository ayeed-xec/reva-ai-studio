use serde_json::Value;
use studio_compute::labels::Labels;
use studio_compute::names::Namespace;
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::WorkloadKind;
use studio_finetune::template::Template;

use crate::support::{
    LARGE_MODEL, Lab, NAMESPACE, Person, SMALL_MODEL, STUDENT_MODEL, Slice, TestResult, lab,
    run_request,
};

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

async fn assert_unprivileged_runs(
    lab: &Lab,
    person: &Person,
    slice: Slice,
    models: &[&str],
) -> TestResult {
    for template in Template::ALL {
        for model in models {
            let booking = lab.book_now(person, slice)?;
            let run = lab
                .started(person, &run_request(booking, template.id(), model))
                .await?;
            let spec = lab.detail(person, &run).await?.body["job_spec"].clone();
            let mut found = Vec::new();
            escalations(&spec, "job", &mut found);
            let pod = &spec["spec"]["template"]["spec"];
            let container = &pod["containers"][0]["securityContext"];

            assert_eq!(
                found,
                Vec::<String>::new(),
                "{} on {model}",
                template.label()
            );
            assert_eq!(spec["kind"], "Job");
            assert_eq!(spec["metadata"]["namespace"], NAMESPACE);
            assert_eq!(pod["automountServiceAccountToken"], false);
            assert_eq!(pod["securityContext"]["runAsNonRoot"], true);
            assert_eq!(container["privileged"], false);
            assert_eq!(container["allowPrivilegeEscalation"], false);
            assert_eq!(
                container["capabilities"]["drop"],
                serde_json::json!(["ALL"])
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn no_template_starts_a_privileged_pod_for_a_student() -> TestResult {
    let lab = lab().await?;
    let student = lab.student().await?;

    assert_unprivileged_runs(
        &lab,
        &student,
        Slice::Student,
        &[SMALL_MODEL, STUDENT_MODEL],
    )
    .await?;

    let workloads = lab
        .compute
        .list_workloads(&Namespace::new(NAMESPACE)?, &Labels::new())
        .await?;
    assert_eq!(workloads.len(), Template::ALL.len() * 2);
    assert!(
        workloads
            .iter()
            .all(|workload| workload.spec.kind == WorkloadKind::BatchJob)
    );
    Ok(())
}

#[tokio::test]
async fn no_template_starts_a_privileged_pod_for_a_researcher() -> TestResult {
    let lab = lab().await?;
    let researcher = lab.researcher().await?;

    assert_unprivileged_runs(
        &lab,
        &researcher,
        Slice::WholeGpu,
        &[SMALL_MODEL, STUDENT_MODEL, LARGE_MODEL],
    )
    .await
}

#[test]
fn the_escalation_check_finds_each_kind_of_privilege() {
    let spec = serde_json::json!({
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
