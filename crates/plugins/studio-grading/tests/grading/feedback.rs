use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_ports::fakes::ScriptedRun;
use studio_ports::grading::{CheckResult, GradingOutcome, GradingRun};

use crate::submissions::release;
use crate::support::{ASSIGNMENT, BATCH, CHECKS, TestResult, class, expect, notebook};

fn crashed(run: &GradingRun) -> ScriptedRun {
    let executed = json!({
        "nbformat": 4,
        "nbformat_minor": 5,
        "metadata": {},
        "cells": [
            { "cell_type": "code", "source": "import pandas as pd", "outputs": [] },
            { "cell_type": "code", "source": "df.head()", "outputs": [{
                "output_type": "error",
                "ename": "NameError",
                "evalue": "name 'df' is not defined",
                "traceback": []
            }] }
        ]
    });
    ScriptedRun {
        takes: Duration::from_secs(2),
        outcome: GradingOutcome::Checked {
            executed: serde_json::to_vec(&executed).unwrap_or_else(|_| run.notebook.clone()),
            checks: vec![
                CheckResult::passed("trains_model", 2),
                CheckResult::failed(
                    "reports_accuracy",
                    1,
                    "AssertionError: expected one printed accuracy, got none",
                ),
            ],
        },
    }
}

#[tokio::test]
async fn feedback_names_the_first_failing_check_its_hint_and_the_crash() -> TestResult {
    let class = class(crashed).await?;
    let teacher = class.teacher("Asha Rao").await?;
    let student = class.student("Aarav Sharma").await?;
    class.publish(ASSIGNMENT, BATCH, CHECKS).await?;
    let submission = class.submit(&student, &notebook("df.head()", None)).await?;
    class.grade_everything_queued().await?;
    release(&class, &teacher).await?;

    let mine = class
        .send(
            Some(&student),
            Method::GET,
            &format!("/api/grading/my/assignments/{ASSIGNMENT}"),
            None,
        )
        .await?;
    let reviewed = class
        .send(
            Some(&teacher),
            Method::GET,
            &format!("/api/grading/submissions/{submission}"),
            None,
        )
        .await?;

    expect(&mine, StatusCode::OK)?;
    let feedback = &mine.json()?["result"]["feedback"];
    assert_eq!(
        feedback["first_failing_check"]["text"],
        "Check 2, reports accuracy: expected one printed accuracy, got none. Hint: Print the accuracy on the last line."
    );
    assert_eq!(feedback["first_failing_check"]["position"], 2);
    assert_eq!(
        feedback["crash"]["text"],
        "Cell 2 stopped with NameError: name 'df' is not defined"
    );
    expect(&reviewed, StatusCode::OK)?;
    assert_eq!(reviewed.json()?["feedback"], *feedback);
    Ok(())
}
