use std::time::Duration;

use async_trait::async_trait;

use super::Faults;
use crate::grading::{GradingError, GradingOutcome, GradingRun, GradingRunner, MeasuredRun};

type Script = Box<dyn Fn(&GradingRun) -> ScriptedRun + Send + Sync>;

/// What a scripted grading run produces, and how long it pretends to take.
///
/// ```
/// use std::time::Duration;
/// use studio_ports::fakes::ScriptedRun;
/// use studio_ports::grading::GradingOutcome;
///
/// let run = ScriptedRun {
///     takes: Duration::from_secs(12),
///     outcome: GradingOutcome::TimedOut { executed: None },
/// };
/// assert_eq!(run.takes.as_secs(), 12);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptedRun {
    /// How long the run would have taken.
    pub takes: Duration,
    /// What the run reports when it finishes inside its time limit.
    pub outcome: GradingOutcome,
}

/// A grading runner that answers each run from a script instead of executing
/// anything. The script sees the run exactly as the runner received it, so a
/// test can tell what was and was not handed over for grading.
///
/// A run whose scripted time exceeds its limit is reported as timed out.
///
/// ```
/// use std::time::Duration;
/// use studio_ports::fakes::{ScriptedGradingRunner, ScriptedRun};
/// use studio_ports::grading::{GradingOutcome, GradingRun, GradingRunner, TimeLimit};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let runner = ScriptedGradingRunner::new(|run: &GradingRun| ScriptedRun {
///     takes: Duration::from_secs(900),
///     outcome: GradingOutcome::Checked { executed: run.notebook.clone(), checks: Vec::new() },
/// });
/// let run = GradingRun {
///     notebook: b"{}".to_vec(),
///     checks: Vec::new(),
///     time_limit: TimeLimit::from_seconds(60)?,
/// };
/// assert_eq!(runner.grade(&run).await?, GradingOutcome::TimedOut { executed: None });
/// # Ok(())
/// # }
/// ```
pub struct ScriptedGradingRunner {
    script: Script,
    faults: Faults<GradingError>,
    peak_memory_mb: Option<u32>,
}

impl ScriptedGradingRunner {
    /// A runner that answers every run with what `script` returns for it.
    #[must_use]
    pub fn new(script: impl Fn(&GradingRun) -> ScriptedRun + Send + Sync + 'static) -> Self {
        Self {
            script: Box::new(script),
            faults: Faults::new(),
            peak_memory_mb: None,
        }
    }

    /// The same runner, reporting `peak_memory_mb` of GPU memory for every
    /// measured run and the scripted time as the measured time.
    ///
    /// ```
    /// use std::time::Duration;
    /// use studio_ports::fakes::{ScriptedGradingRunner, ScriptedRun};
    /// use studio_ports::grading::{GradingOutcome, GradingRun, GradingRunner, TimeLimit};
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// let runner = ScriptedGradingRunner::new(|_: &GradingRun| ScriptedRun {
    ///     takes: Duration::from_secs(30),
    ///     outcome: GradingOutcome::TimedOut { executed: None },
    /// })
    /// .reporting_peak_memory_mb(7_000);
    /// let run = GradingRun { notebook: Vec::new(), checks: Vec::new(), time_limit: TimeLimit::from_seconds(60)? };
    /// let measured = runner.grade_measured(&run).await?;
    /// assert_eq!((measured.seconds, measured.peak_memory_mb), (30, Some(7_000)));
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn reporting_peak_memory_mb(mut self, peak_memory_mb: u32) -> Self {
        self.peak_memory_mb = Some(peak_memory_mb);
        self
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<GradingError> {
        &self.faults
    }
}

#[async_trait]
impl GradingRunner for ScriptedGradingRunner {
    async fn grade(&self, run: &GradingRun) -> Result<GradingOutcome, GradingError> {
        self.faults.admit().await?;
        let scripted = (self.script)(run);
        if scripted.takes > run.time_limit.duration() {
            Ok(GradingOutcome::TimedOut { executed: None })
        } else {
            Ok(scripted.outcome)
        }
    }

    async fn grade_measured(&self, run: &GradingRun) -> Result<MeasuredRun, GradingError> {
        self.faults.admit().await?;
        let scripted = (self.script)(run);
        let seconds = u32::try_from(scripted.takes.as_secs()).unwrap_or(u32::MAX);
        let outcome = if scripted.takes > run.time_limit.duration() {
            GradingOutcome::TimedOut { executed: None }
        } else {
            scripted.outcome
        };
        Ok(MeasuredRun {
            outcome,
            seconds,
            peak_memory_mb: self.peak_memory_mb,
        })
    }
}
