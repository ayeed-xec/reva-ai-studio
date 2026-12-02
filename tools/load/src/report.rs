use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Serialize, Serializer};

use crate::class::{Flow, LabPlan, Plan, Sample, Timing};
use crate::scenario::{Scenario, Seconds, Thresholds};

mod table;

const ANSWER_FLOWS: [Flow; 2] = [Flow::Chat, Flow::LabCall];

#[derive(Debug, Serialize)]
pub struct Report {
    host: String,
    class_size: u32,
    rounds: u32,
    lab: LabState,
    flows: Vec<FlowSummary>,
    checks: Vec<Check>,
    passed: bool,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum LabState {
    NotRequested,
    Skipped { absent_route: &'static str },
    Run { id: String },
}

#[derive(Debug, Serialize)]
struct FlowSummary {
    flow: Flow,
    requests: usize,
    succeeded: usize,
    duration: Option<Spread>,
    first_token: Option<Spread>,
    queue_wait: Option<Spread>,
    failures: BTreeMap<String, usize>,
}

#[derive(Clone, Copy, Debug, Serialize)]
struct Spread {
    #[serde(rename = "p50_seconds", serialize_with = "seconds")]
    p50: Duration,
    #[serde(rename = "p95_seconds", serialize_with = "seconds")]
    p95: Duration,
}

#[derive(Debug, Serialize)]
struct Check {
    rule: String,
    passed: bool,
}

impl Report {
    pub fn new(scenario: &Scenario, plan: &Plan, samples: &[Sample]) -> Self {
        let flows: Vec<FlowSummary> = [Flow::SignIn, Flow::LabOpen, Flow::Chat, Flow::LabCall]
            .into_iter()
            .filter_map(|flow| FlowSummary::of(flow, samples))
            .collect();
        let expected: Vec<Flow> = ANSWER_FLOWS
            .into_iter()
            .filter(|flow| *flow == Flow::Chat || matches!(plan.lab, LabPlan::Open { .. }))
            .collect();
        let checks = checks(&scenario.thresholds, &flows, &expected);
        Self {
            host: scenario.host.to_string(),
            class_size: scenario.class_size.get(),
            rounds: scenario.rounds.get(),
            lab: match &plan.lab {
                LabPlan::Off => LabState::NotRequested,
                LabPlan::Absent { path } => LabState::Skipped { absent_route: path },
                LabPlan::Open { id } => LabState::Run { id: id.clone() },
            },
            passed: checks.iter().all(|check| check.passed),
            flows,
            checks,
        }
    }

    pub fn passed(&self) -> bool {
        self.passed
    }
}

impl FlowSummary {
    fn of(flow: Flow, samples: &[Sample]) -> Option<Self> {
        let mine: Vec<&Sample> = samples
            .iter()
            .filter(|sample| sample.flow == flow)
            .collect();
        if mine.is_empty() {
            return None;
        }
        let timings: Vec<&Timing> = mine
            .iter()
            .filter_map(|sample| sample.outcome.as_ref().ok())
            .collect();
        let mut failures = BTreeMap::new();
        for reason in mine
            .iter()
            .filter_map(|sample| sample.outcome.as_ref().err())
        {
            *failures.entry(reason.clone()).or_insert(0) += 1;
        }
        Some(Self {
            flow,
            requests: mine.len(),
            succeeded: timings.len(),
            duration: Spread::of(timings.iter().map(|timing| Some(timing.total))),
            first_token: Spread::of(timings.iter().map(|timing| timing.first_token)),
            queue_wait: Spread::of(timings.iter().map(|timing| timing.queue_wait)),
            failures,
        })
    }

    fn meets(&self, minimum: u8) -> bool {
        self.succeeded.saturating_mul(100) >= usize::from(minimum).saturating_mul(self.requests)
    }

    fn success_rate(&self) -> String {
        let permille = self
            .succeeded
            .saturating_mul(1000)
            .checked_div(self.requests)
            .unwrap_or_default();
        format!("{}.{} %", permille / 10, permille % 10)
    }
}

impl Spread {
    fn of(durations: impl Iterator<Item = Option<Duration>>) -> Option<Self> {
        let mut sorted: Vec<Duration> = durations.flatten().collect();
        sorted.sort_unstable();
        Some(Self {
            p50: percentile(&sorted, 50)?,
            p95: percentile(&sorted, 95)?,
        })
    }
}

fn percentile(sorted: &[Duration], percent: usize) -> Option<Duration> {
    let rank = sorted.len().saturating_mul(percent).div_ceil(100);
    sorted.get(rank.checked_sub(1)?).copied()
}

fn checks(thresholds: &Thresholds, flows: &[FlowSummary], expected: &[Flow]) -> Vec<Check> {
    let mut checks = Vec::new();
    for flow in expected {
        let summary = flows.iter().find(|summary| summary.flow == *flow);
        let answers = summary.and_then(|summary| summary.duration);
        checks.push(within(*flow, "p95", answers, thresholds.max_p95_seconds));
        if let Some(limit) = thresholds.max_first_token_p95_seconds {
            let first_tokens = summary.and_then(|summary| summary.first_token);
            checks.push(within(*flow, "first token p95", first_tokens, limit));
        }
    }
    let minimum = thresholds.min_success_percent.get();
    checks.extend(flows.iter().map(|summary| Check {
        rule: format!(
            "{} success {} of {} ({}), at least {minimum} %",
            summary.flow,
            summary.succeeded,
            summary.requests,
            summary.success_rate()
        ),
        passed: summary.meets(minimum),
    }));
    checks
}

fn within(flow: Flow, measure: &str, spread: Option<Spread>, limit: Seconds) -> Check {
    match spread {
        Some(spread) => Check {
            rule: format!(
                "{flow} {measure} {} within {limit}",
                Seconds::from(spread.p95)
            ),
            passed: spread.p95 <= limit.duration(),
        },
        None => Check {
            rule: format!("{flow} {measure} within {limit}, but no {flow} request succeeded"),
            passed: false,
        },
    }
}

fn seconds<S: Serializer>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_f64(duration.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::path::Path;
    use std::time::Duration;

    use super::{Report, percentile};
    use crate::class::{Flow, LabPlan, Plan, Sample, Timing};
    use crate::scenario::Scenario;

    const SCENARIO: &str = r#"
        host = "https://studio.example.org"
        class_size = 2
        rounds = 1
        ramp_seconds = 0
        ask_every_seconds = 0

        [thresholds]
        max_p95_seconds = 30
        min_success_percent = 95
        max_first_token_p95_seconds = 5
    "#;

    fn millis(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn answered(flow: Flow, total: u64, first_token: u64) -> Sample {
        Sample {
            flow,
            outcome: Ok(Timing {
                total: millis(total),
                first_token: Some(millis(first_token)),
                queue_wait: None,
            }),
        }
    }

    fn signed_in() -> Sample {
        Sample {
            flow: Flow::SignIn,
            outcome: Ok(Timing {
                total: millis(80),
                first_token: None,
                queue_wait: None,
            }),
        }
    }

    fn plan(lab: LabPlan) -> Plan {
        Plan {
            model: "student-chat".to_owned(),
            lab,
        }
    }

    #[test]
    fn takes_the_nearest_rank_percentile() {
        let sorted: Vec<Duration> = (1..=20).map(millis).collect();

        assert_eq!(percentile(&sorted, 50), Some(millis(10)));
        assert_eq!(percentile(&sorted, 95), Some(millis(19)));
        assert_eq!(percentile(&sorted[..1], 95), Some(millis(1)));
        assert_eq!(percentile(&[], 50), None);
    }

    #[test]
    fn passes_a_class_whose_answers_fit_the_budget() -> Result<(), Box<dyn Error>> {
        let scenario = Scenario::parse(SCENARIO, Path::new("class.toml"))?;
        let samples = [
            signed_in(),
            signed_in(),
            answered(Flow::Chat, 900, 200),
            answered(Flow::Chat, 1_200, 300),
        ];

        let report = Report::new(&scenario, &plan(LabPlan::Off), &samples);

        assert!(report.passed(), "{report}");
        Ok(())
    }

    #[test]
    fn fails_when_a_failed_sign_in_drops_success_below_the_minimum() -> Result<(), Box<dyn Error>> {
        let scenario = Scenario::parse(SCENARIO, Path::new("class.toml"))?;
        let refused = Sample {
            flow: Flow::SignIn,
            outcome: Err(
                "/api/auth/local/sign-in answered 401 Unauthorized (wrong_credentials)".to_owned(),
            ),
        };
        let samples = [signed_in(), refused, answered(Flow::Chat, 900, 200)];

        let report = Report::new(&scenario, &plan(LabPlan::Off), &samples);
        let printed = report.to_string();

        assert!(!report.passed());
        assert!(
            printed.contains("FAIL  sign-in success 1 of 2 (50.0 %)"),
            "{printed}"
        );
        assert!(
            printed.contains("1 × /api/auth/local/sign-in answered 401"),
            "{printed}"
        );
        Ok(())
    }

    #[test]
    fn fails_when_the_slowest_answers_exceed_the_p95_budget() -> Result<(), Box<dyn Error>> {
        let scenario = Scenario::parse(SCENARIO, Path::new("class.toml"))?;
        let samples = [
            signed_in(),
            answered(Flow::Chat, 900, 200),
            answered(Flow::Chat, 31_000, 300),
        ];

        let report = Report::new(&scenario, &plan(LabPlan::Off), &samples);
        let printed = report.to_string();

        assert!(!report.passed());
        assert!(
            printed.contains("FAIL  chat p95 31.00 s within 30.00 s"),
            "{printed}"
        );
        Ok(())
    }

    #[test]
    fn fails_an_open_lab_that_produced_no_answers() -> Result<(), Box<dyn Error>> {
        let scenario = Scenario::parse(SCENARIO, Path::new("class.toml"))?;
        let samples = [signed_in(), answered(Flow::Chat, 900, 200)];
        let lab = LabPlan::Open {
            id: "tensors-101".to_owned(),
        };

        let report = Report::new(&scenario, &plan(lab), &samples);
        let printed = report.to_string();

        assert!(!report.passed());
        assert!(
            printed.contains("but no lab call request succeeded"),
            "{printed}"
        );
        Ok(())
    }

    #[test]
    fn names_the_absent_route_when_the_lab_flow_is_skipped() -> Result<(), Box<dyn Error>> {
        let scenario = Scenario::parse(SCENARIO, Path::new("class.toml"))?;
        let samples = [signed_in(), answered(Flow::Chat, 900, 200)];
        let lab = LabPlan::Absent {
            path: "/api/notebooks/sessions",
        };

        let report = Report::new(&scenario, &plan(lab), &samples);
        let json = serde_json::to_value(&report)?;

        assert!(report.passed(), "{report}");
        assert_eq!(json["lab"]["absent_route"], "/api/notebooks/sessions");
        assert_eq!(json["flows"][1]["duration"]["p95_seconds"], 0.9);
        Ok(())
    }
}
