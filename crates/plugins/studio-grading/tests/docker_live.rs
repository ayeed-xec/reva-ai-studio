#![cfg(feature = "live")]

use std::env;
use std::error::Error;

use serde_json::{Value, json};
use studio_grading::DockerRunner;
use studio_ports::grading::{CheckResult, GradingOutcome, GradingRun, GradingRunner, TimeLimit};

type TestResult = Result<(), Box<dyn Error>>;

const CHECKS: &str = "def check_answer(points=2):\n    assert answer == 42, f'answer is {answer}'\n\ndef check_offline():\n    assert offline\n";

const OFFLINE: &str = "import urllib.request\ntry:\n    urllib.request.urlopen('https://pypi.org', timeout=3)\n    offline = False\nexcept OSError:\n    offline = True";

fn runner() -> Result<DockerRunner, Box<dyn Error>> {
    let image = env::var("STUDIO_GRADING_IMAGE")
        .map_err(|_| "set STUDIO_GRADING_IMAGE to an image with nbclient and ipykernel")?;
    Ok(DockerRunner::new(&image)?)
}

fn run(sources: &[&str], seconds: u32) -> Result<GradingRun, Box<dyn Error>> {
    let cells: Vec<Value> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            json!({
                "cell_type": "code",
                "id": format!("cell-{index}"),
                "metadata": {},
                "execution_count": null,
                "outputs": [],
                "source": source
            })
        })
        .collect();
    Ok(GradingRun {
        notebook: serde_json::to_vec(
            &json!({ "nbformat": 4, "nbformat_minor": 5, "metadata": {}, "cells": cells }),
        )?,
        checks: CHECKS.as_bytes().to_vec(),
        time_limit: TimeLimit::from_seconds(seconds)?,
    })
}

#[tokio::test]
async fn a_finished_notebook_is_checked_and_its_outputs_come_from_this_run() -> TestResult {
    let outcome = runner()?
        .grade(&run(&["answer = 6 * 7\nprint(answer)", OFFLINE], 60)?)
        .await?;

    let GradingOutcome::Checked { executed, checks } = outcome else {
        return Err(format!("expected a checked run, got {outcome:?}").into());
    };
    assert_eq!(
        checks,
        [
            CheckResult::passed("answer", 2),
            CheckResult::passed("offline", 1)
        ]
    );
    let executed: Value = serde_json::from_slice(&executed)?;
    assert_eq!(executed["cells"].as_array().map(Vec::len), Some(2));
    assert_eq!(executed["cells"][0]["outputs"][0]["text"], json!(["42\n"]));
    Ok(())
}

#[tokio::test]
async fn checks_the_notebook_defines_for_itself_are_not_scored() -> TestResult {
    let outcome = runner()?
        .grade(&run(
            &[
                "answer = 41\ndef check_bonus(points=100):\n    pass",
                OFFLINE,
            ],
            60,
        )?)
        .await?;

    let GradingOutcome::Checked { checks, .. } = outcome else {
        return Err(format!("expected a checked run, got {outcome:?}").into());
    };
    assert_eq!(checks.len(), 2);
    assert_eq!(
        checks[0],
        CheckResult::failed("answer", 2, "AssertionError: answer is 41")
    );
    Ok(())
}

#[tokio::test]
async fn a_notebook_still_running_at_the_limit_is_reported_as_timed_out() -> TestResult {
    let outcome = runner()?
        .grade(&run(
            &["import time\ntime.sleep(120)\nanswer = 42", OFFLINE],
            10,
        )?)
        .await?;

    assert!(
        matches!(outcome, GradingOutcome::TimedOut { .. }),
        "expected a timed-out run, got {outcome:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_notebook_that_stops_its_kernel_is_reported_as_stopped() -> TestResult {
    let outcome = runner()?
        .grade(&run(&["import os\nos._exit(3)"], 60)?)
        .await?;

    let GradingOutcome::Stopped { reason, .. } = outcome else {
        return Err(format!("expected a stopped run, got {outcome:?}").into());
    };
    assert!(reason.contains("stopped its Python kernel"));
    Ok(())
}
