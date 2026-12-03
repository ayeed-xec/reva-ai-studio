use std::error::Error;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::{Workload, WorkloadKind, WorkloadPhase};
use studio_plugin::Plugin;
use studio_ports::datasets::SmallDataset;
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use time::Duration;
use uuid::Uuid;

use crate::pod_security::escalations;
use crate::support::{CLASS_CONFIG, Lab, NAMESPACE, Person, SMALL_MODEL, TestResult, lab_with};

const DATASET: &str =
    "{\"text\": \"Q: What is 2+2? A: 4\"}\n{\"text\": \"Q: Capital of India? A: New Delhi\"}\n";
const DEFAULT_NEED_MIB: &str = "3226";

async fn class_lab(changes: &[(&str, &str)]) -> Result<Lab, Box<dyn Error>> {
    let mut config = CLASS_CONFIG.to_owned();
    for (from, to) in changes {
        config = config.replace(from, to);
    }
    lab_with(&config).await
}

async fn dataset(lab: &Lab, person: &Person) -> Result<String, Box<dyn Error>> {
    let answer = lab
        .send(
            person,
            Method::POST,
            "/datasets",
            Some(&json!({ "name": "quiz-answers", "content": DATASET })),
        )
        .await?;
    assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body);
    Ok(answer.body["id"]
        .as_str()
        .ok_or("no dataset id")?
        .to_owned())
}

fn class_run(dataset: &str) -> Value {
    json!({
        "name": "quiz-qlora-1",
        "base_model": SMALL_MODEL,
        "dataset_id": dataset,
        "lora_rank": 16,
        "micro_batch": 2,
        "seq_len": 512,
        "epochs": 1,
    })
}

async fn submit(
    lab: &Lab,
    person: &Person,
    run: &Value,
) -> Result<(StatusCode, Value), Box<dyn Error>> {
    let answer = lab
        .send(person, Method::POST, "/class-runs", Some(run))
        .await?;
    Ok((answer.status, answer.body))
}

async fn submitted(lab: &Lab, person: &Person) -> Result<String, Box<dyn Error>> {
    let dataset = dataset(lab, person).await?;
    let (status, body) = submit(lab, person, &class_run(&dataset)).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    Ok(body["id"].as_str().ok_or("no run id")?.to_owned())
}

async fn workload(lab: &Lab, name: &str) -> Result<Option<Workload>, Box<dyn Error>> {
    Ok(lab
        .compute
        .workload(&Namespace::new(NAMESPACE)?, &WorkloadName::new(name)?)
        .await?)
}

fn handle_name(run: &str) -> Result<String, Box<dyn Error>> {
    Ok(format!("finetune-{}", Uuid::parse_str(run)?.simple()))
}

async fn runners_ready(lab: &Lab, slices: u16) -> TestResult {
    for slice in 0..slices {
        let name = WorkloadName::new(format!("finetune-class-gpu-{slice}"))?;
        assert!(
            lab.compute
                .set_phase(&Namespace::new(NAMESPACE)?, &name, WorkloadPhase::Running)
        );
    }
    pass(lab).await
}

async fn pass(lab: &Lab) -> TestResult {
    let handler = lab
        .plugin
        .jobs()
        .into_iter()
        .find(|handler| handler.kind() == "finetune.admit_class_runs")
        .ok_or("the class queue job is not registered")?;
    handler.run(json!({}), lab.state.clone()).await?;
    Ok(())
}

async fn state_of(lab: &Lab, person: &Person, run: &str) -> Result<Value, Box<dyn Error>> {
    Ok(lab.detail(person, run).await?.body)
}

fn after<'a>(command: &'a [String], flag: &str) -> Option<&'a str> {
    command
        .iter()
        .position(|argument| argument == flag)
        .and_then(|at| command.get(at + 1))
        .map(String::as_str)
}

#[tokio::test]
async fn a_class_run_waits_for_a_class_gpu_share_then_trains_under_its_memory_cap() -> TestResult {
    let lab = class_lab(&[]).await?;
    let student = lab.student().await?;

    let run = submitted(&lab, &student).await?;
    let waiting = state_of(&lab, &student, &run).await?;
    let runner = workload(&lab, "finetune-class-gpu-0")
        .await?
        .ok_or("no runner was created")?;
    runners_ready(&lab, 2).await?;
    let started = state_of(&lab, &student, &run).await?;
    let handle = workload(&lab, &handle_name(&run)?)
        .await?
        .ok_or("no handle job was created")?;

    assert_eq!(waiting["state"], "waiting");
    assert_eq!(waiting["queue"]["ahead"], 0);
    assert_eq!(runner.spec.kind, WorkloadKind::Session);
    assert_eq!(
        runner
            .spec
            .gpu
            .as_ref()
            .map(|gpu| (gpu.resource.to_string(), gpu.count.get())),
        Some(("nvidia.com/mig-1g.24gb".to_owned(), 1))
    );
    assert_eq!(
        runner.spec.pinned_node.as_ref().map(ToString::to_string),
        Some("worker-2".to_owned())
    );
    let claims: Vec<String> = runner
        .spec
        .volumes
        .iter()
        .map(|volume| volume.claim.to_string())
        .collect();
    assert_eq!(claims, ["finetune-artefacts"]);
    assert_eq!(
        runner.spec.env.get("HF_HOME").map(String::as_str),
        Some("/artefacts/finetune/hf-cache")
    );
    assert_eq!(started["state"], "starting");
    assert_eq!(started["reserved_mib"], 3226);
    assert_eq!(handle.spec.kind, WorkloadKind::BatchJob);
    assert!(handle.spec.gpu.is_none());
    assert_eq!(
        after(&handle.spec.command, "--memory-cap-mib"),
        Some(DEFAULT_NEED_MIB)
    );
    assert_eq!(after(&handle.spec.command, "--minutes"), Some("30"));
    assert_eq!(after(&handle.spec.command, "--recipe"), Some("student"));
    assert_eq!(after(&handle.spec.command, "--max-steps"), Some("200"));
    assert_eq!(
        handle
            .spec
            .env
            .get("REVA_DATASET_PART_000")
            .map(String::as_str),
        Some(DATASET)
    );
    let mut found = Vec::new();
    escalations(&started["job_spec"], "job", &mut found);
    assert_eq!(found, Vec::<String>::new());
    assert_eq!(
        started["job_spec"]["spec"]["template"]["spec"]["securityContext"]["runAsNonRoot"],
        true
    );
    Ok(())
}

#[tokio::test]
async fn refuses_a_run_too_big_for_the_class_gpu_in_plain_words() -> TestResult {
    let lab = class_lab(&[("budget_gib = 22", "budget_gib = 4")]).await?;
    let student = lab.student().await?;
    let dataset = dataset(&lab, &student).await?;
    let mut run = class_run(&dataset);
    run["micro_batch"] = json!(4);
    run["seq_len"] = json!(1024);

    let (status, body) = submit(&lab, &student, &run).await?;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "class_limit");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .starts_with("Qwen2.5 0.5B is too big for the class GPU with these settings"),
        "{body}"
    );
    assert_eq!(lab.run_count().await?, 0);
    Ok(())
}

#[tokio::test]
async fn a_student_runs_one_fine_tune_at_a_time() -> TestResult {
    let lab = class_lab(&[]).await?;
    let student = lab.student().await?;
    submitted(&lab, &student).await?;
    let dataset = dataset_named(&lab, &student, "second").await?;

    let (status, body) = submit(&lab, &student, &class_run(&dataset)).await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "class_run_active");
    assert_eq!(lab.run_count().await?, 1);
    Ok(())
}

async fn dataset_named(lab: &Lab, person: &Person, name: &str) -> Result<String, Box<dyn Error>> {
    let answer = lab
        .send(
            person,
            Method::POST,
            "/datasets",
            Some(&json!({ "name": name, "content": DATASET })),
        )
        .await?;
    Ok(answer.body["id"]
        .as_str()
        .ok_or("no dataset id")?
        .to_owned())
}

#[tokio::test]
async fn a_finished_run_keeps_its_report_and_spends_the_days_minutes() -> TestResult {
    let lab = class_lab(&[]).await?;
    let student = lab.student().await?;
    let run = submitted(&lab, &student).await?;
    runners_ready(&lab, 2).await?;
    lab.clock.advance(Duration::minutes(91));
    assert!(lab.compute.finish(
        &Namespace::new(NAMESPACE)?,
        &WorkloadName::new(handle_name(&run)?)?,
        WorkloadPhase::Succeeded,
        r#"{"summary": "Trained 120 steps in 28 minutes.", "loss": [{"step": 10, "loss": 2.3}, {"step": 20, "loss": 1.9}], "sample": {"prompt": "Q: 2+2?", "answer": "4"}}"#,
    ));
    pass(&lab).await?;

    let finished = state_of(&lab, &student, &run).await?;
    let options = lab
        .send(&student, Method::GET, "/run-options", None)
        .await?
        .body;
    let dataset = dataset_named(&lab, &student, "again").await?;
    let (status, refusal) = submit(&lab, &student, &class_run(&dataset)).await?;

    assert_eq!(finished["state"], "succeeded");
    assert_eq!(finished["outcome"], "Trained 120 steps in 28 minutes.");
    assert_eq!(finished["report"]["loss"][1]["loss"], 1.9);
    assert_eq!(finished["report"]["sample"]["answer"], "4");
    assert_eq!(finished["artefacts"][0]["kind"], "adapter");
    assert_eq!(options["class"]["minutes_left"], 0);
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refusal["code"], "no_minutes_left");
    Ok(())
}

fn enrol(lab: &Lab, batch: Uuid, person: &Person) {
    lab.roster.enrol(
        BatchId::from_uuid(batch),
        RosterEntry {
            roll_number: person.caller.user().as_uuid().to_string(),
            display_name: "Fixture student".to_owned(),
            email: format!("{}@example.org", person.caller.user().as_uuid()),
            person: Some(PersonId::from_uuid(person.caller.user().as_uuid())),
        },
    );
}

#[tokio::test]
async fn the_oldest_run_goes_first_unless_a_lab_window_is_open_for_another_batch() -> TestResult {
    let one_place = [
        ("slices = 2", "slices = 1"),
        ("runs_per_slice = 4", "runs_per_slice = 1"),
    ];
    for window in [false, true] {
        let lab = class_lab(&one_place).await?;
        let batch = Uuid::now_v7();
        lab.roster.name(BatchId::from_uuid(batch), "CSE 3A");
        let early = lab.student().await?;
        let in_lab = lab.student().await?;
        enrol(&lab, batch, &in_lab);
        let early_run = submitted(&lab, &early).await?;
        lab.clock.advance(Duration::minutes(1));
        let lab_run = submitted(&lab, &in_lab).await?;
        if window {
            let teacher = lab.teacher(batch).await?;
            let opened = lab
                .send(
                    &teacher,
                    Method::POST,
                    "/lab-windows",
                    Some(&json!({ "batch_id": batch, "minutes": 60 })),
                )
                .await?;
            assert_eq!(opened.status, StatusCode::CREATED, "{}", opened.body);
            let listed = lab
                .send(&teacher, Method::GET, "/lab-windows", None)
                .await?;
            assert_eq!(listed.body["windows"][0]["batch"], "CSE 3A");
        }

        runners_ready(&lab, 1).await?;

        let (first, second) = if window {
            (&lab_run, &early_run)
        } else {
            (&early_run, &lab_run)
        };
        let owner = |run: &String| if run == &early_run { &early } else { &in_lab };
        assert_eq!(
            state_of(&lab, owner(first), first).await?["state"],
            "starting",
            "window {window}"
        );
        let behind = state_of(&lab, owner(second), second).await?;
        assert_eq!(behind["state"], "waiting", "window {window}");
        assert_eq!(behind["queue"]["ahead"], 0);
        assert!(behind["queue"]["expected_start"].is_string());
    }
    Ok(())
}

#[tokio::test]
async fn only_a_teacher_of_the_batch_opens_its_lab_window() -> TestResult {
    let lab = class_lab(&[]).await?;
    let teacher = lab.teacher(Uuid::now_v7()).await?;
    let student = lab.student().await?;

    let elsewhere = lab
        .send(
            &teacher,
            Method::POST,
            "/lab-windows",
            Some(&json!({ "batch_id": Uuid::now_v7(), "minutes": 60 })),
        )
        .await?;
    let by_student = lab
        .send(
            &student,
            Method::POST,
            "/lab-windows",
            Some(&json!({ "batch_id": Uuid::now_v7(), "minutes": 60 })),
        )
        .await?;

    assert_eq!(elsewhere.status, StatusCode::FORBIDDEN);
    assert_eq!(elsewhere.body["code"], "not_batch_teacher");
    assert_eq!(by_student.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn refuses_a_dataset_that_is_not_one_example_per_line() -> TestResult {
    let lab = class_lab(&[("dataset_max_kib = 256", "dataset_max_kib = 1")]).await?;
    let student = lab.student().await?;
    let cases = [
        ("not json\n", "Line 1"),
        ("{\"prompt\": \"no text field\"}\n", "Line 1"),
        ("", "no examples"),
    ];

    for (content, expected) in cases {
        let answer = lab
            .send(
                &student,
                Method::POST,
                "/datasets",
                Some(&json!({ "name": "bad", "content": content })),
            )
            .await?;
        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{content}");
        assert!(
            answer.body["message"]
                .as_str()
                .unwrap_or_default()
                .contains(expected),
            "{}",
            answer.body
        );
    }
    let large = DATASET.repeat(40);
    let too_large = lab
        .send(
            &student,
            Method::POST,
            "/datasets",
            Some(&json!({ "name": "large", "content": large })),
        )
        .await?;
    assert_eq!(too_large.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        too_large.body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("1 KB")
    );
    Ok(())
}

#[tokio::test]
async fn offers_a_student_the_class_gpu_and_their_minutes_instead_of_bookings() -> TestResult {
    let lab = class_lab(&[]).await?;
    let student = lab.student().await?;
    dataset(&lab, &student).await?;

    let options = lab
        .send(&student, Method::GET, "/run-options", None)
        .await?
        .body;

    assert_eq!(options["scope"], "student");
    assert_eq!(options["bookings"], json!([]));
    assert_eq!(options["class"]["models"][0]["id"], SMALL_MODEL);
    assert_eq!(options["class"]["models"][0]["needs_mib"], 3226);
    assert_eq!(options["class"]["minutes_left"], 90);
    assert_eq!(options["class"]["gpu_shares"], 2);
    assert_eq!(options["class"]["datasets"][0]["examples"], 2);
    assert_eq!(options["can_open_lab_windows"], false);
    Ok(())
}

#[tokio::test]
async fn only_students_in_the_batches_the_policy_names_start_class_runs() -> TestResult {
    let lab = class_lab(&[]).await?;
    let chosen = Uuid::now_v7();
    let other = Uuid::now_v7();
    let inside = lab.student().await?;
    let outside = lab.student().await?;
    enrol(&lab, chosen, &inside);
    enrol(&lab, other, &outside);
    let inside_data = dataset(&lab, &inside).await?;
    let outside_data = dataset(&lab, &outside).await?;

    lab.state.features.set(
        &studio_finetune::CLASS_BATCHES,
        &json!({ "all": false, "batches": [chosen] }),
    )?;

    let (status, refusal) = submit(&lab, &outside, &class_run(&outside_data)).await?;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refusal}");
    assert_eq!(refusal["code"], "batch_not_allowed");
    let (status, body) = submit(&lab, &inside, &class_run(&inside_data)).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(
        lab.plugin.running_work(lab.state.clone()).await?,
        ["1 class run is waiting for a GPU. It waits until fine-tuning is back on."]
    );

    lab.state
        .features
        .set(&studio_finetune::CLASS_BATCHES, &json!({ "all": true }))?;

    let (status, body) = submit(&lab, &outside, &class_run(&outside_data)).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    Ok(())
}

#[tokio::test]
async fn a_small_dataset_from_the_library_can_train_a_class_run() -> TestResult {
    let lab = class_lab(&[]).await?;
    let student = lab.student().await?;
    let person = PersonId::from_uuid(student.caller.user().as_uuid());
    let library_id = Uuid::now_v7();
    lab.library.keep_small(
        person,
        SmallDataset {
            id: library_id,
            name: "Quiz answers".to_owned(),
            version: 3,
            bytes: u64::try_from(DATASET.len())?,
            created_at: lab.now(),
        },
        DATASET,
    );
    lab.library.keep_small(
        person,
        SmallDataset {
            id: Uuid::now_v7(),
            name: "Whole textbook".to_owned(),
            version: 1,
            bytes: 10 * 1_024 * 1_024,
            created_at: lab.now(),
        },
        "",
    );

    let listed = lab.send(&student, Method::GET, "/datasets", None).await?;
    let (status, body) = submit(&lab, &student, &class_run(&library_id.to_string())).await?;

    assert_eq!(listed.body["library"].as_array().map(Vec::len), Some(1));
    assert_eq!(listed.body["library"][0]["name"], "Quiz answers");
    assert_eq!(listed.body["library"][0]["version"], 3);
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let copied = lab.send(&student, Method::GET, "/datasets", None).await?;
    assert_eq!(
        copied.body["datasets"][0]["name"],
        "Quiz answers (library v3)"
    );
    assert_eq!(copied.body["datasets"][0]["examples"], 2);
    Ok(())
}
