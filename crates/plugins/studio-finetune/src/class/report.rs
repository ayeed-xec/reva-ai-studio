use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;

use crate::class::store;
use crate::domain::{Change, RunState};
use crate::error::FinetuneError;
use crate::run::RunId;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct RunReport {
    #[serde(default)]
    pub(crate) summary: Option<String>,
    #[serde(default)]
    pub(crate) error: Option<String>,
    #[serde(default)]
    pub(crate) loss: Vec<LossPoint>,
    #[serde(default)]
    pub(crate) sample: Option<SampleAnswer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct LossPoint {
    pub(crate) step: u32,
    pub(crate) loss: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SampleAnswer {
    pub(crate) prompt: String,
    pub(crate) answer: String,
}

pub(crate) fn read(message: Option<&str>) -> Option<RunReport> {
    message.and_then(|text| serde_json::from_str(text).ok())
}

pub(crate) fn explain(change: &mut Change, report: &RunReport) {
    let said = match change.state {
        RunState::Succeeded => report.summary.clone(),
        RunState::Failed => report
            .error
            .as_ref()
            .map(|error| format!("The training run failed: {error}")),
        RunState::Waiting | RunState::Starting | RunState::Running | RunState::Stopped => None,
    };
    if said.is_some() {
        change.outcome = said;
    }
}

pub(crate) async fn record(
    executor: impl PgExecutor<'_>,
    run: RunId,
    report: &RunReport,
) -> Result<(), FinetuneError> {
    let value = serde_json::to_value(report).map_err(FinetuneError::Encode)?;
    store::record_report(executor, run, &value).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{LossPoint, explain, read};
    use crate::domain::{Change, RunState};

    #[test]
    fn reads_the_loss_curve_and_sample_answer_the_trainer_left() -> Result<(), &'static str> {
        let report = read(Some(
            r#"{"summary": "Trained 200 steps in 14 minutes.", "loss": [{"step": 10, "loss": 2.31}, {"step": 20, "loss": 1.87}], "sample": {"prompt": "Q: 2+2?", "answer": "4"}}"#,
        ));

        let report = report.ok_or("the report did not parse")?;
        assert_eq!(
            report.loss,
            [
                LossPoint {
                    step: 10,
                    loss: 2.31
                },
                LossPoint {
                    step: 20,
                    loss: 1.87
                }
            ]
        );
        assert_eq!(
            report.sample.map(|sample| sample.answer),
            Some("4".to_owned())
        );
        Ok(())
    }

    #[test]
    fn ignores_a_message_that_is_not_a_report() {
        assert_eq!(read(Some("Error: out of memory")), None);
        assert_eq!(read(None), None);
    }

    #[test]
    fn a_failed_run_says_what_the_trainer_reported() -> Result<(), &'static str> {
        let mut change = Change {
            state: RunState::Failed,
            outcome: Some("The training job failed: BackoffLimitExceeded".to_owned()),
            remove_workload: false,
        };
        let report = read(Some(r#"{"error": "the dataset has no examples"}"#))
            .ok_or("the report did not parse")?;

        explain(&mut change, &report);

        assert_eq!(
            change.outcome.as_deref(),
            Some("The training run failed: the dataset has no examples")
        );
        Ok(())
    }
}
