use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::scenario::{Percent, Seconds};

pub mod agentic;
pub mod ai_crowd;
pub mod booking;
pub mod client;
pub mod lab_day;
pub mod overlap;

pub use client::{Agent, Client, Outcome};

#[derive(Debug, Deserialize)]
pub struct Common {
    pub host: Url,
    pub report: Option<PathBuf>,
    #[serde(default)]
    pub ramp_seconds: Option<Seconds>,
    pub thresholds: Thresholds,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thresholds {
    pub min_success_percent: Percent,
    #[serde(default)]
    pub max_p95_seconds: BTreeMap<String, Seconds>,
}

#[derive(Debug, thiserror::Error)]
pub enum DrillError {
    #[error("could not read the drill file {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not a valid drill file: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{0}")]
    Setup(String),
}

pub fn load<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, DrillError> {
    let text = std::fs::read_to_string(path).map_err(|source| DrillError::Read {
        path: path.to_owned(),
        source,
    })?;
    parse(&text, path)
}

pub fn parse<T: for<'de> Deserialize<'de>>(text: &str, path: &Path) -> Result<T, DrillError> {
    toml::from_str(text).map_err(|source| DrillError::Parse {
        path: path.to_owned(),
        source,
    })
}

#[derive(Debug, Clone)]
pub struct Record {
    pub flow: &'static str,
    pub elapsed: Duration,
    pub ok: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Default)]
pub struct Tally {
    records: Vec<Record>,
}

impl Tally {
    pub fn outcome(&mut self, flow: &'static str, outcome: &Outcome) {
        self.records.push(Record {
            flow,
            elapsed: outcome.elapsed,
            ok: outcome.ok(),
            reason: (!outcome.ok()).then(|| outcome.reason()),
        });
    }

    pub fn push(&mut self, record: Record) {
        self.records.push(record);
    }

    pub fn absorb(&mut self, other: Tally) {
        self.records.extend(other.records);
    }

    pub fn summaries(&self) -> Vec<FlowStats> {
        let mut flows: BTreeMap<&'static str, Vec<&Record>> = BTreeMap::new();
        for record in &self.records {
            flows.entry(record.flow).or_default().push(record);
        }
        flows
            .into_iter()
            .map(|(flow, records)| {
                let mut times: Vec<Duration> = records
                    .iter()
                    .filter(|record| record.ok)
                    .map(|record| record.elapsed)
                    .collect();
                times.sort_unstable();
                let mut failures = BTreeMap::new();
                for reason in records.iter().filter_map(|record| record.reason.as_ref()) {
                    *failures.entry(reason.clone()).or_insert(0) += 1;
                }
                FlowStats {
                    flow,
                    requests: records.len(),
                    succeeded: times.len(),
                    p50_seconds: percentile(&times, 50).map(|d| d.as_secs_f64()),
                    p95_seconds: percentile(&times, 95).map(|d| d.as_secs_f64()),
                    p99_seconds: percentile(&times, 99).map(|d| d.as_secs_f64()),
                    failures,
                }
            })
            .collect()
    }
}

pub fn percentile<T: Copy>(sorted: &[T], percent: usize) -> Option<T> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (sorted.len() * percent).div_ceil(100).max(1);
    sorted.get(rank - 1).copied()
}

#[derive(Debug, Serialize)]
pub struct FlowStats {
    pub flow: &'static str,
    pub requests: usize,
    pub succeeded: usize,
    pub p50_seconds: Option<f64>,
    pub p95_seconds: Option<f64>,
    pub p99_seconds: Option<f64>,
    pub failures: BTreeMap<String, usize>,
}

impl FlowStats {
    fn success_percent(&self) -> f64 {
        if self.requests == 0 {
            return 0.0;
        }
        let succeeded = u32::try_from(self.succeeded).unwrap_or(u32::MAX);
        let requests = u32::try_from(self.requests).unwrap_or(u32::MAX);
        f64::from(succeeded) * 100.0 / f64::from(requests)
    }
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub rule: String,
    pub passed: bool,
}

#[derive(Debug, Serialize)]
pub struct DrillReport {
    pub drill: &'static str,
    pub host: String,
    pub flows: Vec<FlowStats>,
    pub measures: BTreeMap<String, f64>,
    pub notes: Vec<String>,
    pub checks: Vec<Check>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<agentic::StepStats>,
    pub passed: bool,
}

impl DrillReport {
    pub fn new(drill: &'static str, common: &Common, tally: &Tally) -> Self {
        let flows = tally.summaries();
        let mut checks = Vec::new();
        let minimum = f64::from(common.thresholds.min_success_percent.get());
        for stats in &flows {
            checks.push(Check {
                rule: format!(
                    "{} success {:.1} % is at least {minimum} %",
                    stats.flow,
                    stats.success_percent()
                ),
                passed: stats.success_percent() >= minimum,
            });
        }
        for (flow, limit) in &common.thresholds.max_p95_seconds {
            let measured = flows
                .iter()
                .find(|stats| stats.flow == flow)
                .and_then(|stats| stats.p95_seconds);
            checks.push(match measured {
                Some(p95) => Check {
                    rule: format!("{flow} p95 {p95:.2} s is at most {limit}"),
                    passed: p95 <= limit.duration().as_secs_f64(),
                },
                None => Check {
                    rule: format!("{flow} p95 is at most {limit}, but no {flow} request succeeded"),
                    passed: false,
                },
            });
        }
        let mut report = Self {
            drill,
            host: common.host.to_string(),
            flows,
            measures: BTreeMap::new(),
            notes: Vec::new(),
            checks,
            steps: Vec::new(),
            passed: false,
        };
        report.settle();
        report
    }

    pub fn measure(&mut self, name: &str, value: f64) {
        self.measures.insert(name.to_owned(), value);
    }

    pub fn check(&mut self, rule: String, passed: bool) {
        self.checks.push(Check { rule, passed });
        self.settle();
    }

    pub fn note(&mut self, note: String) {
        self.notes.push(note);
    }

    fn settle(&mut self) {
        self.passed = !self.checks.is_empty() && self.checks.iter().all(|check| check.passed);
    }
}

impl fmt::Display for DrillReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Drill {} against {}", self.drill, self.host)?;
        writeln!(
            f,
            "{:<22} {:>8} {:>8} {:>9} {:>9} {:>9}",
            "flow", "requests", "success", "p50 s", "p95 s", "p99 s"
        )?;
        let seconds =
            |value: Option<f64>| value.map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"));
        for stats in &self.flows {
            writeln!(
                f,
                "{:<22} {:>8} {:>7.1}% {:>9} {:>9} {:>9}",
                stats.flow,
                stats.requests,
                stats.success_percent(),
                seconds(stats.p50_seconds),
                seconds(stats.p95_seconds),
                seconds(stats.p99_seconds),
            )?;
            for (reason, count) in &stats.failures {
                writeln!(f, "    {count} x {reason}")?;
            }
        }
        if !self.steps.is_empty() {
            writeln!(f)?;
            agentic::table(f, &self.steps)?;
        }
        for (name, value) in &self.measures {
            writeln!(f, "{name}: {value}")?;
        }
        for note in &self.notes {
            writeln!(f, "note: {note}")?;
        }
        for check in &self.checks {
            let mark = if check.passed { "pass" } else { "FAIL" };
            writeln!(f, "{mark}  {}", check.rule)?;
        }
        writeln!(f, "{}", if self.passed { "PASSED" } else { "FAILED" })
    }
}

pub async fn sign_in(
    client: &Client,
    account: &crate::accounts::Account,
    tally: &mut Tally,
) -> Option<Agent> {
    let started = std::time::Instant::now();
    match client.sign_in(account).await {
        Ok(agent) => {
            tally.push(Record {
                flow: "sign_in",
                elapsed: started.elapsed(),
                ok: true,
                reason: None,
            });
            Some(agent)
        }
        Err(outcome) => {
            tally.outcome("sign_in", &outcome);
            None
        }
    }
}

pub fn when(value: &str) -> Result<String, DrillError> {
    when_from(value, time::OffsetDateTime::now_utc())
}

pub fn when_from(value: &str, now: time::OffsetDateTime) -> Result<String, DrillError> {
    let format = time::format_description::well_known::Rfc3339;
    let Some(hours) = value
        .strip_prefix('+')
        .and_then(|rest| rest.strip_suffix('h'))
    else {
        return time::OffsetDateTime::parse(value, &format)
            .map(|_| value.to_owned())
            .map_err(|e| {
                DrillError::Setup(format!("{value} is not an RFC 3339 time or +<hours>h: {e}"))
            });
    };
    let hours: i64 = hours
        .parse()
        .map_err(|_| DrillError::Setup(format!("{value} is not +<hours>h")))?;
    let hour = now
        .to_offset(time::UtcOffset::UTC)
        .replace_minute(0)
        .and_then(|t| t.replace_second(0))
        .and_then(|t| t.replace_nanosecond(0))
        .map_err(|e| DrillError::Setup(e.to_string()))?;
    (hour + time::Duration::hours(hours))
        .format(&format)
        .map_err(|e| DrillError::Setup(e.to_string()))
}

pub fn arrival(ramp: Option<Seconds>, index: usize, count: usize) -> Duration {
    let Some(ramp) = ramp else {
        return Duration::ZERO;
    };
    if count <= 1 {
        return Duration::ZERO;
    }
    let index = u32::try_from(index).unwrap_or(u32::MAX);
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    ramp.duration().mul_f64(f64::from(index) / f64::from(count))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Outcome, Tally, percentile, when_from};
    use serde_json::Value;

    fn outcome(status: u16, millis: u64) -> Outcome {
        Outcome {
            status,
            code: (status >= 400).then(|| "calendar_conflict".to_owned()),
            body: Value::Null,
            elapsed: Duration::from_millis(millis),
        }
    }

    #[test]
    fn resolves_hours_from_now_to_the_start_of_an_hour() -> Result<(), Box<dyn std::error::Error>> {
        let now = time::OffsetDateTime::parse(
            "2027-01-11T15:11:07.5+05:30",
            &time::format_description::well_known::Rfc3339,
        )?;

        assert_eq!(when_from("+72h", now)?, "2027-01-14T09:00:00Z");
        assert_eq!(when_from("+0h", now)?, "2027-01-11T09:00:00Z");
        assert_eq!(
            when_from("2027-02-01T10:00:00Z", now)?,
            "2027-02-01T10:00:00Z"
        );
        assert!(when_from("next tuesday", now).is_err());
        assert!(when_from("+xh", now).is_err());
        Ok(())
    }

    #[test]
    fn nearest_rank_percentiles() {
        let values: Vec<u32> = (1..=100).collect();
        assert_eq!(percentile(&values, 50), Some(50));
        assert_eq!(percentile(&values, 95), Some(95));
        assert_eq!(percentile(&values, 99), Some(99));
        assert_eq!(percentile(&[7_u32], 95), Some(7));
        assert_eq!(percentile::<u32>(&[], 95), None);
    }

    #[test]
    fn summarises_success_and_failure_reasons_per_flow() {
        let mut tally = Tally::default();
        tally.outcome("request", &outcome(200, 10));
        tally.outcome("request", &outcome(409, 5));
        tally.outcome("request", &outcome(201, 30));
        tally.outcome("preview", &outcome(0, 1));

        let flows = tally.summaries();

        assert_eq!(flows.len(), 2);
        let preview = &flows[0];
        assert_eq!(preview.flow, "preview");
        assert_eq!(preview.failures.get("unreachable"), Some(&1));
        let request = &flows[1];
        assert_eq!((request.requests, request.succeeded), (3, 2));
        assert_eq!(request.p95_seconds, Some(0.03));
        assert_eq!(request.failures.get("409 calendar_conflict"), Some(&1));
    }
}
