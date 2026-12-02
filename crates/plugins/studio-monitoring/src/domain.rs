use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use studio_ports::metrics::{GpuReading, Reading};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const HOT_GPU_CELSIUS: f64 = 82.0;
const SLOW_FIRST_TOKEN_SECONDS: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub(crate) struct AlertId(Uuid);

impl AlertId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "monitoring_rule", rename_all = "snake_case")]
pub(crate) enum Rule {
    GpuTemperature,
    FirstTokenLatency,
}

impl Rule {
    pub(crate) fn threshold(self) -> f64 {
        match self {
            Self::GpuTemperature => HOT_GPU_CELSIUS,
            Self::FirstTokenLatency => SLOW_FIRST_TOKEN_SECONDS,
        }
    }

    pub(crate) fn verdict(self, reading: Reading) -> Verdict {
        match reading {
            Reading::NoData => Verdict::Unknown,
            Reading::Value(value) if value >= self.threshold() => Verdict::Breached(value),
            Reading::Value(_) => Verdict::Clear,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Verdict {
    Breached(f64),
    Clear,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Observation {
    pub(crate) rule: Rule,
    pub(crate) subject: String,
    pub(crate) verdict: Verdict,
}

impl Observation {
    pub(crate) fn of(rule: Rule, subject: String, reading: Reading) -> Self {
        Self {
            rule,
            subject,
            verdict: rule.verdict(reading),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenAlert {
    pub(crate) id: AlertId,
    pub(crate) rule: Rule,
    pub(crate) subject: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    Fire {
        rule: Rule,
        subject: String,
        value: f64,
    },
    Persist {
        id: AlertId,
        value: f64,
    },
    Resolve {
        id: AlertId,
    },
}

pub(crate) fn changes(open: &[OpenAlert], observations: &[Observation]) -> Vec<Change> {
    observations
        .iter()
        .filter_map(|observation| {
            let alert = open.iter().find(|alert| {
                alert.rule == observation.rule && alert.subject == observation.subject
            });
            match (alert, observation.verdict) {
                (None, Verdict::Breached(value)) => Some(Change::Fire {
                    rule: observation.rule,
                    subject: observation.subject.clone(),
                    value,
                }),
                (Some(alert), Verdict::Breached(value)) => Some(Change::Persist {
                    id: alert.id,
                    value,
                }),
                (Some(alert), Verdict::Clear) => Some(Change::Resolve { id: alert.id }),
                (None, Verdict::Clear) | (_, Verdict::Unknown) => None,
            }
        })
        .collect()
}

pub(crate) fn hottest_gpus(readings: &[GpuReading]) -> Vec<(String, Reading)> {
    let mut hottest: BTreeMap<(String, u32), Reading> = BTreeMap::new();
    for reading in readings {
        let key = (reading.device.node.to_string(), reading.device.index);
        let warmest = match (hottest.get(&key).copied(), reading.reading) {
            (Some(Reading::Value(seen)), Reading::Value(value)) => Reading::Value(seen.max(value)),
            (Some(Reading::Value(seen)), Reading::NoData) => Reading::Value(seen),
            (_, current) => current,
        };
        hottest.insert(key, warmest);
    }
    hottest
        .into_iter()
        .map(|((node, index), reading)| (gpu_subject(&node, index), reading))
        .collect()
}

pub(crate) fn gpu_subject(node: &str, index: u32) -> String {
    format!("{node} GPU {index}")
}

pub(crate) fn evaluation_minute(at: OffsetDateTime) -> OffsetDateTime {
    at.replace_second(0)
        .and_then(|at| at.replace_nanosecond(0))
        .unwrap_or(at)
}

pub(crate) fn next_evaluation(after: OffsetDateTime) -> OffsetDateTime {
    evaluation_minute(after).saturating_add(Duration::MINUTE)
}

#[cfg(test)]
mod tests {
    use studio_ports::gpu::{GpuDevice, NodeName};
    use studio_ports::metrics::{GpuReading, Reading};
    use studio_ports::value::InvalidValue;
    use time::error::ComponentRange;

    use super::*;

    fn open(rule: Rule, subject: &str) -> OpenAlert {
        OpenAlert {
            id: AlertId::generate(),
            rule,
            subject: subject.to_owned(),
        }
    }

    fn seen(rule: Rule, subject: &str, value: f64) -> Observation {
        Observation::of(rule, subject.to_owned(), Reading::Value(value))
    }

    fn reading(
        node: &str,
        index: u32,
        mig: Option<u32>,
        value: Option<f64>,
    ) -> Result<GpuReading, InvalidValue> {
        let node = NodeName::new(node)?;
        Ok(GpuReading {
            device: match mig {
                Some(instance) => GpuDevice::mig(node, index, instance),
                None => GpuDevice::whole(node, index),
            },
            reading: value.map_or(Reading::NoData, Reading::Value),
        })
    }

    #[test]
    fn a_gpu_at_the_thermal_limit_fires_and_one_below_it_does_not() {
        let observations = [
            seen(Rule::GpuTemperature, "worker-2 GPU 0", 82.0),
            seen(Rule::GpuTemperature, "worker-2 GPU 1", 81.9),
        ];

        assert_eq!(
            changes(&[], &observations),
            [Change::Fire {
                rule: Rule::GpuTemperature,
                subject: "worker-2 GPU 0".to_owned(),
                value: 82.0,
            }]
        );
    }

    #[test]
    fn a_firing_alert_still_breached_stays_open_with_the_new_value() {
        let alert = open(Rule::FirstTokenLatency, "reva-student-chat");

        let found = changes(
            std::slice::from_ref(&alert),
            &[seen(Rule::FirstTokenLatency, "reva-student-chat", 41.0)],
        );

        assert_eq!(
            found,
            [Change::Persist {
                id: alert.id,
                value: 41.0
            }]
        );
    }

    #[test]
    fn a_firing_alert_resolves_when_the_reading_is_back_under_the_threshold() {
        let alert = open(Rule::GpuTemperature, "worker-1 GPU 0");

        let found = changes(
            std::slice::from_ref(&alert),
            &[seen(Rule::GpuTemperature, "worker-1 GPU 0", 70.0)],
        );

        assert_eq!(found, [Change::Resolve { id: alert.id }]);
    }

    #[test]
    fn missing_data_neither_fires_nor_resolves() {
        let alert = open(Rule::GpuTemperature, "worker-1 GPU 0");
        let observations = [
            Observation::of(
                Rule::GpuTemperature,
                "worker-1 GPU 0".to_owned(),
                Reading::NoData,
            ),
            Observation::of(
                Rule::GpuTemperature,
                "worker-1 GPU 1".to_owned(),
                Reading::NoData,
            ),
        ];

        assert_eq!(changes(&[alert], &observations), []);
    }

    #[test]
    fn the_same_subject_under_another_rule_is_a_separate_alert() {
        let alert = open(Rule::GpuTemperature, "shared-name");

        let found = changes(
            &[alert],
            &[seen(Rule::FirstTokenLatency, "shared-name", 35.0)],
        );

        assert_eq!(
            found,
            [Change::Fire {
                rule: Rule::FirstTokenLatency,
                subject: "shared-name".to_owned(),
                value: 35.0,
            }]
        );
    }

    #[test]
    fn mig_slices_report_the_temperature_of_their_gpu_once() -> Result<(), InvalidValue> {
        let readings = [
            reading("worker-1", 0, Some(1), Some(61.0))?,
            reading("worker-1", 0, Some(2), Some(64.0))?,
            reading("worker-1", 1, Some(1), None)?,
            reading("worker-1", 1, Some(2), None)?,
            reading("worker-2", 0, None, Some(70.0))?,
        ];

        assert_eq!(
            hottest_gpus(&readings),
            [
                ("worker-1 GPU 0".to_owned(), Reading::Value(64.0)),
                ("worker-1 GPU 1".to_owned(), Reading::NoData),
                ("worker-2 GPU 0".to_owned(), Reading::Value(70.0)),
            ]
        );
        Ok(())
    }

    #[test]
    fn evaluations_fall_on_whole_minutes() -> Result<(), ComponentRange> {
        let nine_fourteen = OffsetDateTime::from_unix_timestamp(1_796_202_840)?;
        let at = nine_fourteen + Duration::milliseconds(37_250);

        assert_eq!(evaluation_minute(at), nine_fourteen);
        assert_eq!(next_evaluation(at), nine_fourteen + Duration::MINUTE);
        Ok(())
    }
}
