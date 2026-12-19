use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_compute::labels::Labels;
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::WorkloadPhase;
use uuid::Uuid;

use crate::support::{
    CONFIG, LARGE_MODEL, Lab, NAMESPACE, Person, SMALL_MODEL, Slice, TestResult, lab, lab_with,
    run_request,
};

fn set_phase(lab: &Lab, run: &str, phase: WorkloadPhase) -> TestResult {
    let name = WorkloadName::new(format!("finetune-{}", Uuid::parse_str(run)?.simple()))?;
    assert!(
        lab.compute
            .set_phase(&Namespace::new(NAMESPACE)?, &name, phase)
    );
    Ok(())
}

async fn finished_run(
    lab: &Lab,
    holder: &Person,
    template: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let booking = lab.book_now(holder, Slice::Share)?;
    let mut request = run_request(booking, template, SMALL_MODEL);
    request["name"] = json!("headlines-first");
    request["lora_rank"] = json!(8);
    let run = lab.started(holder, &request).await?;
    set_phase(lab, &run, WorkloadPhase::Succeeded)?;
    assert_eq!(lab.detail(holder, &run).await?.body["state"], "succeeded");
    Ok(run)
}

fn continuing(
    lab: &Lab,
    holder: &Person,
    earlier: &str,
) -> Result<Value, Box<dyn std::error::Error>> {
    let booking = lab.book_now(holder, Slice::WholeGpu)?;
    let mut request = run_request(booking, "lora", LARGE_MODEL);
    request["continue_from"] = json!(earlier);
    Ok(request)
}

#[tokio::test]
async fn a_run_continues_an_earlier_adapter_with_its_base_model_and_rank() -> TestResult {
    let config = format!("{CONFIG}\nartefact_claim = \"finetune-artefacts\"\n");
    let lab = lab_with(&config).await?;
    let holder = lab.researcher().await?;
    let earlier = finished_run(&lab, &holder, "lora").await?;

    let run = lab
        .started(&holder, &continuing(&lab, &holder, &earlier)?)
        .await?;

    let detail = lab.detail(&holder, &run).await?.body;
    assert_eq!(detail["base_model"], SMALL_MODEL);
    assert_eq!(detail["lora_rank"], 8);
    assert_eq!(detail["continued_from"], earlier.as_str());
    assert_eq!(detail["continued_from_name"], "headlines-first");
    let container = &detail["job_spec"]["spec"]["template"]["spec"]["containers"][0];
    assert_eq!(
        container["volumeMounts"][1],
        json!({
            "name": "volume-1",
            "mountPath": format!("/artefacts/finetune/{earlier}/adapter"),
            "subPath": format!("{earlier}/adapter"),
            "readOnly": true,
        })
    );
    let workload = lab
        .compute
        .list_workloads(&Namespace::new(NAMESPACE)?, &Labels::new())
        .await?
        .into_iter()
        .find(|workload| {
            workload
                .spec
                .name
                .to_string()
                .ends_with(&run.replace('-', ""))
        })
        .ok_or("the continuing run has no workload")?;
    assert_eq!(
        workload.spec.command[workload.spec.command.len() - 4..],
        [
            "--resume-adapter".to_owned(),
            format!("/artefacts/finetune/{earlier}/adapter"),
            "--artefact-root".to_owned(),
            "/artefacts/finetune".to_owned(),
        ]
    );
    assert_eq!(
        workload.spec.volumes[1].sub_path,
        Some(format!("{earlier}/adapter"))
    );
    assert!(workload.spec.volumes[1].read_only);
    let list = lab.send(&holder, Method::GET, "/runs", None).await?.body;
    assert_eq!(list["runs"][0]["continued_from_name"], "headlines-first");
    assert_eq!(list["runs"][1]["continued_from"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn nobody_continues_another_persons_run() -> TestResult {
    let lab = lab().await?;
    let owner = lab.researcher().await?;
    let other = lab.researcher().await?;
    let earlier = finished_run(&lab, &owner, "lora").await?;

    let answer = lab
        .start(&other, &continuing(&lab, &other, &earlier)?)
        .await?;

    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert_eq!(answer.body["code"], "continue_run_not_found");
    assert_eq!(lab.run_count().await?, 1);
    let options = lab
        .send(&other, Method::GET, "/run-options", None)
        .await?
        .body;
    assert_eq!(options["continuable"], json!([]));
    Ok(())
}

#[tokio::test]
async fn a_run_that_has_not_finished_cannot_be_continued() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let booking = lab.book_now(&holder, Slice::Share)?;
    let earlier = lab
        .started(&holder, &run_request(booking, "lora", SMALL_MODEL))
        .await?;
    set_phase(&lab, &earlier, WorkloadPhase::Running)?;

    let answer = lab
        .start(&holder, &continuing(&lab, &holder, &earlier)?)
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(answer.body["code"], "cannot_continue_run");
    assert_eq!(lab.run_count().await?, 1);
    let options = lab
        .send(&holder, Method::GET, "/run-options", None)
        .await?
        .body;
    assert_eq!(options["continuable"], json!([]));
    Ok(())
}

#[tokio::test]
async fn a_run_continues_only_with_the_same_template() -> TestResult {
    let lab = lab().await?;
    let holder = lab.researcher().await?;
    let earlier = finished_run(&lab, &holder, "qlora").await?;

    let answer = lab
        .start(&holder, &continuing(&lab, &holder, &earlier)?)
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(answer.body["code"], "cannot_continue_run");
    let options = lab
        .send(&holder, Method::GET, "/run-options", None)
        .await?
        .body;
    assert_eq!(options["continuable"][0]["id"], earlier.as_str());
    assert_eq!(options["continuable"][0]["template"], "qlora");
    assert_eq!(options["continuable"][0]["lora_rank"], 8);
    Ok(())
}
