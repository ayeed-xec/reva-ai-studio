use serde_json::Value;
use studio_ports::grading::CheckResult;

use crate::checks::DeclaredCheck;

const LONGEST_ERROR: usize = 300;
const FAILED_ASSERTION: &str = "AssertionError:";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Feedback {
    pub first_failing_check: Option<FailedCheck>,
    pub crash: Option<Crash>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedCheck {
    pub position: usize,
    pub name: String,
    pub message: String,
    pub hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crash {
    pub cell: usize,
    pub error: String,
    pub message: String,
}

pub fn first_failing_check(
    checks: &[CheckResult],
    declared: &[DeclaredCheck],
) -> Option<FailedCheck> {
    let (index, check) = checks.iter().enumerate().find(|(_, check)| !check.passed)?;
    let message = check
        .message
        .strip_prefix(FAILED_ASSERTION)
        .unwrap_or(&check.message)
        .trim();
    Some(FailedCheck {
        position: index + 1,
        name: check.name.replace('_', " "),
        message: message.to_owned(),
        hint: declared
            .iter()
            .find(|declared| declared.name == check.name)
            .and_then(|declared| declared.hint.clone()),
    })
}

pub fn crash(executed: &[u8]) -> Option<Crash> {
    let notebook: Value = serde_json::from_slice(executed).ok()?;
    notebook
        .get("cells")?
        .as_array()?
        .iter()
        .filter(|cell| cell.get("cell_type").and_then(Value::as_str) == Some("code"))
        .enumerate()
        .find_map(|(index, cell)| {
            let error = cell.get("outputs")?.as_array()?.iter().find(|output| {
                output.get("output_type").and_then(Value::as_str) == Some("error")
            })?;
            Some(Crash {
                cell: index + 1,
                error: error.get("ename")?.as_str()?.to_owned(),
                message: error
                    .get("evalue")
                    .and_then(Value::as_str)
                    .and_then(|text| text.lines().next())
                    .unwrap_or_default()
                    .chars()
                    .take(LONGEST_ERROR)
                    .collect(),
            })
        })
}

impl FailedCheck {
    pub fn text(&self) -> String {
        let mut text = format!("Check {}, {}", self.position, self.name);
        if self.message.is_empty() {
            text.push_str(" did not pass.");
        } else {
            text.push_str(": ");
            text.push_str(&self.message);
            if !self.message.ends_with(['.', '!', '?']) {
                text.push('.');
            }
        }
        if let Some(hint) = &self.hint {
            text.push_str(" Hint: ");
            text.push_str(hint);
        }
        text
    }
}

impl Crash {
    pub fn text(&self) -> String {
        if self.message.is_empty() {
            format!("Cell {} stopped with {}", self.cell, self.error)
        } else {
            format!(
                "Cell {} stopped with {}: {}",
                self.cell, self.error, self.message
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use studio_ports::grading::CheckResult;

    use super::{crash, first_failing_check};
    use crate::checks::DeclaredCheck;

    #[test]
    fn names_the_first_failing_check_with_its_hint() {
        let checks = [
            CheckResult::passed("loads_the_data", 1),
            CheckResult::passed("cleans_the_text", 1),
            CheckResult::failed(
                "tokenizer_output",
                2,
                "AssertionError: expected 12 tokens, got 9",
            ),
            CheckResult::failed("macro_f1", 3, "AssertionError:"),
        ];
        let declared = [DeclaredCheck {
            name: "tokenizer_output".to_owned(),
            points: 2,
            hint: Some("Split on whitespace before counting.".to_owned()),
        }];

        let failed = first_failing_check(&checks, &declared).map(|check| check.text());

        assert_eq!(
            failed.as_deref(),
            Some(
                "Check 3, tokenizer output: expected 12 tokens, got 9. Hint: Split on whitespace before counting."
            )
        );
    }

    #[test]
    fn a_check_failing_without_a_message_says_it_did_not_pass() {
        let checks = [CheckResult::failed("macro_f1", 3, "AssertionError:")];

        let failed = first_failing_check(&checks, &[]).map(|check| check.text());

        assert_eq!(failed.as_deref(), Some("Check 1, macro f1 did not pass."));
    }

    #[test]
    fn every_check_passing_leaves_nothing_to_explain() {
        assert_eq!(
            first_failing_check(&[CheckResult::passed("macro_f1", 3)], &[]),
            None
        );
    }

    #[test]
    fn names_the_first_code_cell_that_raised_and_its_error() -> Result<(), serde_json::Error> {
        let executed = serde_json::to_vec(&json!({
            "cells": [
                { "cell_type": "markdown", "source": "# Lab 4" },
                { "cell_type": "code", "outputs": [] },
                { "cell_type": "code", "outputs": [{ "output_type": "stream", "text": "ok" }] },
                { "cell_type": "code", "outputs": [] },
                { "cell_type": "code", "outputs": [] },
                { "cell_type": "code", "outputs": [] },
                { "cell_type": "code", "outputs": [{
                    "output_type": "error",
                    "ename": "NameError",
                    "evalue": "name 'df' is not defined",
                    "traceback": ["..."]
                }] },
                { "cell_type": "code", "outputs": [{ "output_type": "error", "ename": "KeyError", "evalue": "'label'" }] }
            ]
        }))?;

        assert_eq!(
            crash(&executed).map(|crash| crash.text()).as_deref(),
            Some("Cell 6 stopped with NameError: name 'df' is not defined")
        );
        Ok(())
    }

    #[test]
    fn a_notebook_without_errors_did_not_crash() -> Result<(), serde_json::Error> {
        let executed =
            serde_json::to_vec(&json!({ "cells": [{ "cell_type": "code", "outputs": [] }] }))?;

        assert_eq!(crash(&executed), None);
        assert_eq!(crash(b"not a notebook"), None);
        Ok(())
    }
}
