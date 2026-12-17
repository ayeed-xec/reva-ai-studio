use std::fmt;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use url::Url;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub host: Url,
    pub class_size: NonZeroU32,
    pub rounds: NonZeroU32,
    pub ramp_seconds: Seconds,
    pub ask_every_seconds: Seconds,
    pub report: Option<PathBuf>,
    pub lab: Option<Lab>,
    pub thresholds: Thresholds,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lab {
    pub id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thresholds {
    pub max_p95_seconds: Seconds,
    pub min_success_percent: Percent,
    pub max_first_token_p95_seconds: Option<Seconds>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "f64")]
pub struct Seconds(Duration);

impl Seconds {
    pub fn duration(self) -> Duration {
        self.0
    }
}

impl From<Duration> for Seconds {
    fn from(duration: Duration) -> Self {
        Self(duration)
    }
}

impl TryFrom<f64> for Seconds {
    type Error = String;

    fn try_from(seconds: f64) -> Result<Self, Self::Error> {
        Duration::try_from_secs_f64(seconds)
            .map(Self)
            .map_err(|_| format!("{seconds} is not a number of seconds zero or above"))
    }
}

impl fmt::Display for Seconds {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:.2} s", self.0.as_secs_f64())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "u8")]
pub struct Percent(pub(crate) u8);

impl Percent {
    pub fn get(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for Percent {
    type Error = String;

    fn try_from(percent: u8) -> Result<Self, Self::Error> {
        if percent <= 100 {
            Ok(Self(percent))
        } else {
            Err(format!("{percent} is not a percentage from 0 to 100"))
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ScenarioError {
    #[error("could not read the scenario {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not a valid load scenario: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
}

impl Scenario {
    pub fn load(path: &Path) -> Result<Self, ScenarioError> {
        let text = std::fs::read_to_string(path).map_err(|source| ScenarioError::Read {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(&text, path)
    }

    pub fn parse(text: &str, path: &Path) -> Result<Self, ScenarioError> {
        toml::from_str(text).map_err(|source| ScenarioError::Parse {
            path: path.to_owned(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::path::Path;
    use std::time::Duration;

    use super::{Scenario, ScenarioError};

    const CLASS: &str = r#"
        host = "https://studio.example.org"
        class_size = 60
        rounds = 5
        ramp_seconds = 30
        ask_every_seconds = 60

        [thresholds]
        max_p95_seconds = 30
        min_success_percent = 95
    "#;

    #[test]
    fn reads_a_class_without_the_lab_flow() -> Result<(), Box<dyn Error>> {
        let scenario = Scenario::parse(CLASS, Path::new("class.toml"))?;

        assert_eq!(scenario.class_size.get(), 60);
        assert_eq!(
            scenario.ask_every_seconds.duration(),
            Duration::from_secs(60)
        );
        assert_eq!(scenario.thresholds.min_success_percent.get(), 95);
        assert!(scenario.lab.is_none());
        assert!(scenario.thresholds.max_first_token_p95_seconds.is_none());
        Ok(())
    }

    #[test]
    fn reads_fractions_of_a_second_and_the_lab_to_open() -> Result<(), Box<dyn Error>> {
        let text = CLASS.replace("ramp_seconds = 30", "ramp_seconds = 0.5")
            + "max_first_token_p95_seconds = 2.5\n\n[lab]\nid = \"tensors-101\"\n";

        let scenario = Scenario::parse(&text, Path::new("class.toml"))?;

        assert_eq!(scenario.ramp_seconds.duration(), Duration::from_millis(500));
        assert_eq!(
            scenario.lab.map(|lab| lab.id).as_deref(),
            Some("tensors-101")
        );
        Ok(())
    }

    #[test]
    fn refuses_a_success_rate_above_one_hundred_percent() {
        let text = CLASS.replace("min_success_percent = 95", "min_success_percent = 120");

        let refused = Scenario::parse(&text, Path::new("class.toml"));

        assert!(matches!(refused, Err(ScenarioError::Parse { .. })));
    }

    #[test]
    fn refuses_a_negative_wait() {
        let text = CLASS.replace("ramp_seconds = 30", "ramp_seconds = -1");

        let refused = Scenario::parse(&text, Path::new("class.toml"));

        assert!(matches!(refused, Err(ScenarioError::Parse { .. })));
    }
}
