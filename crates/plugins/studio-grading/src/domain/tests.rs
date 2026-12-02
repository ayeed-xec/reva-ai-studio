use std::num::NonZeroU32;

use serde_json::{Value, json};
use studio_ports::grading::{CheckResult, GradingOutcome, TimeLimit};

use time::{Duration, OffsetDateTime};

use super::{Reason, SubmissionState, adjusted_points, cleared_notebook, extended_due, grade};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn notebook(outputs: &Value, count: &Value, cell_metadata: &Value) -> Vec<u8> {
    json!({
        "nbformat": 4,
        "nbformat_minor": 5,
        "metadata": { "kernelspec": { "name": "python3" }, "language_info": { "version": "3.12.4" } },
        "cells": [
            { "cell_type": "markdown", "id": "intro", "metadata": {}, "source": ["# Lab 4\n", "Train the model."] },
            {
                "cell_type": "code",
                "id": "train",
                "metadata": cell_metadata,
                "execution_count": count,
                "outputs": outputs,
                "source": ["model.fit(features, labels)\n", "print(model.score(features, labels))"]
            }
        ]
    })
    .to_string()
    .into_bytes()
}

fn ten() -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(9)
}

fn two_minutes() -> Result<TimeLimit, Box<dyn std::error::Error>> {
    Ok(TimeLimit::from_seconds(120)?)
}

#[test]
fn clearing_makes_edited_outputs_identical_to_the_clean_rerun() -> TestResult {
    let edited = notebook(
        &json!([{ "output_type": "stream", "name": "stdout", "text": "accuracy: 0.99\n" }]),
        &json!(41),
        &json!({ "execution": { "iopub.status.idle": "2026-12-01T10:00:00Z" }, "scrolled": true }),
    );
    let rerun = notebook(
        &json!([{ "output_type": "stream", "name": "stdout", "text": "accuracy: 0.42\n" }]),
        &json!(1),
        &json!({}),
    );

    assert_eq!(cleared_notebook(&edited)?, cleared_notebook(&rerun)?);
    Ok(())
}

#[test]
fn clearing_keeps_every_source_line_and_no_output() -> TestResult {
    let submitted = notebook(
        &json!([{ "output_type": "stream", "name": "stdout", "text": "accuracy: 0.99\n" }]),
        &json!(3),
        &json!({}),
    );

    let cleared: Value = serde_json::from_slice(&cleared_notebook(&submitted)?)?;

    assert_eq!(
        cleared["cells"][1]["source"],
        "model.fit(features, labels)\nprint(model.score(features, labels))"
    );
    assert_eq!(cleared["cells"][1]["outputs"], json!([]));
    assert_eq!(cleared["cells"][1]["execution_count"], Value::Null);
    assert_eq!(cleared["metadata"], json!({}));
    Ok(())
}

#[test]
fn clearing_refuses_a_file_that_is_not_a_notebook() {
    let refused = cleared_notebook(b"%PDF-1.7").map_err(|invalid| invalid.to_string());

    assert_eq!(
        refused,
        Err("The file is not a Jupyter notebook. Upload the .ipynb file of your lab.".to_owned())
    );
}

#[test]
fn clearing_refuses_a_notebook_in_an_old_format() {
    let old = json!({ "nbformat": 3, "worksheets": [] }).to_string();

    assert!(cleared_notebook(old.as_bytes()).is_err());
}

#[test]
fn a_checked_run_earns_the_points_of_the_checks_that_passed() -> TestResult {
    let outcome = GradingOutcome::Checked {
        executed: Vec::new(),
        checks: vec![
            CheckResult::passed("loads_data", 4),
            CheckResult::failed("beats_baseline", 6, "AssertionError: 0.61 < 0.78"),
        ],
    };

    let graded = grade(&outcome, ten(), two_minutes()?);

    assert_eq!(graded.state, SubmissionState::Graded);
    assert_eq!(graded.earned, 4);
    assert_eq!(graded.detail, None);
    Ok(())
}

#[test]
fn a_timed_out_run_earns_nothing_and_names_the_limit() -> TestResult {
    let graded = grade(
        &GradingOutcome::TimedOut { executed: None },
        ten(),
        two_minutes()?,
    );

    assert_eq!(graded.state, SubmissionState::TimedOut);
    assert_eq!(graded.earned, 0);
    assert!(
        graded
            .detail
            .is_some_and(|detail| detail.contains("120-second time limit"))
    );
    Ok(())
}

#[test]
fn checks_worth_a_different_total_stop_the_run_instead_of_scoring_it() -> TestResult {
    let outcome = GradingOutcome::Checked {
        executed: Vec::new(),
        checks: vec![CheckResult::passed("loads_data", 4)],
    };

    let graded = grade(&outcome, ten(), two_minutes()?);

    assert_eq!(graded.state, SubmissionState::Stopped);
    assert_eq!(graded.earned, 0);
    assert!(
        graded
            .detail
            .is_some_and(|detail| detail.contains("awards 4 points in total"))
    );
    Ok(())
}

#[test]
fn an_adjustment_cannot_exceed_what_the_assignment_is_worth() {
    assert_eq!(adjusted_points(10, ten()), Ok(10));
    assert!(adjusted_points(11, ten()).is_err());
}

#[test]
fn an_adjustment_needs_a_reason() {
    assert!(Reason::for_score("   ").is_err());
    assert!(
        Reason::for_score("Re-run after the dataset path was fixed in the lab bundle.").is_ok()
    );
}

#[test]
fn an_extension_ends_after_the_batch_due_date() {
    let due = OffsetDateTime::UNIX_EPOCH + Duration::days(7);

    assert!(extended_due(due, due).is_err());
    assert_eq!(
        extended_due(due + Duration::hours(1), due),
        Ok(due + Duration::hours(1))
    );
    assert!(Reason::for_extension(" ").is_err());
}
