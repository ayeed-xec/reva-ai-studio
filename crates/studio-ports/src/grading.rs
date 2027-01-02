//! Running a submitted notebook, then its lab's checks, in a clean container.
//!
//! The runner is handed the notebook with every output already removed, so
//! nothing the student's browser produced can reach the score.

use std::num::NonZeroU32;
use std::time::Duration;

use async_trait::async_trait;
use thiserror::Error;

use crate::value::InvalidValue;

/// Executes one notebook top to bottom in a fresh environment with a time
/// limit, then runs the lab's `checks.py` against the state it left.
///
/// A notebook that runs past the limit, or that stops its own kernel, is an
/// outcome to record, not an error. An error means the runner itself could
/// not be used and the run should be tried again later.
///
/// ```
/// use std::time::Duration;
/// use studio_ports::fakes::{ScriptedGradingRunner, ScriptedRun};
/// use studio_ports::grading::{CheckResult, GradingOutcome, GradingRun, GradingRunner, TimeLimit};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let checked = GradingOutcome::Checked {
///     executed: b"{}".to_vec(),
///     checks: vec![CheckResult::passed("loads_the_data", 2)],
/// };
/// let answer = checked.clone();
/// let runner = ScriptedGradingRunner::new(move |_: &GradingRun| ScriptedRun {
///     takes: Duration::from_secs(5),
///     outcome: answer.clone(),
/// });
/// let run = GradingRun {
///     notebook: b"{}".to_vec(),
///     checks: b"def check_loads_the_data(): pass".to_vec(),
///     time_limit: TimeLimit::from_seconds(60)?,
/// };
/// assert_eq!(runner.grade(&run).await?, checked);
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait GradingRunner: Send + Sync {
    /// Executes `run` and reports what happened.
    async fn grade(&self, run: &GradingRun) -> Result<GradingOutcome, GradingError>;

    /// How many runs this runner is expected to execute at the same time.
    fn at_once(&self) -> NonZeroU32 {
        NonZeroU32::MIN
    }

    /// Executes `run` and reports what happened with how long it took and,
    /// when the runner can see it, the peak GPU memory it used.
    ///
    /// The default times the run on the wall clock and reports no memory, so
    /// a runner without a GPU view is still measured for time.
    async fn grade_measured(&self, run: &GradingRun) -> Result<MeasuredRun, GradingError> {
        let started = std::time::Instant::now();
        let outcome = self.grade(run).await?;
        Ok(MeasuredRun {
            outcome,
            seconds: u32::try_from(started.elapsed().as_secs()).unwrap_or(u32::MAX),
            peak_memory_mb: None,
        })
    }
}

/// A grading outcome with what the run used.
///
/// ```
/// use studio_ports::grading::{GradingOutcome, MeasuredRun};
///
/// let run = MeasuredRun {
///     outcome: GradingOutcome::TimedOut { executed: None },
///     seconds: 42,
///     peak_memory_mb: Some(5_000),
/// };
/// assert_eq!(run.peak_memory_mb, Some(5_000));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasuredRun {
    /// What the run produced.
    pub outcome: GradingOutcome,
    /// How long the run took, in whole seconds.
    pub seconds: u32,
    /// The most GPU memory the run held, when the runner reports it.
    pub peak_memory_mb: Option<u32>,
}

/// One notebook to execute and the checks to run after it.
///
/// ```
/// use studio_ports::grading::{GradingRun, TimeLimit};
///
/// let run = GradingRun {
///     notebook: br#"{"cells": [], "nbformat": 4, "nbformat_minor": 5, "metadata": {}}"#.to_vec(),
///     checks: b"def check_nothing(): pass".to_vec(),
///     time_limit: TimeLimit::from_seconds(120)?,
/// };
/// assert_eq!(run.time_limit.seconds(), 120);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradingRun {
    /// The notebook as JSON, with outputs and execution counts removed.
    pub notebook: Vec<u8>,
    /// The source of the lab's `checks.py`.
    pub checks: Vec<u8>,
    /// How long the notebook and its checks may run together.
    pub time_limit: TimeLimit,
}

/// How long one grading run may take: 10 to 180 seconds, so a run and the
/// start of its kernel always end inside the job runner's five-minute lease.
///
/// ```
/// use studio_ports::grading::TimeLimit;
///
/// assert_eq!(TimeLimit::from_seconds(90)?.seconds(), 90);
/// assert!(TimeLimit::from_seconds(5).is_err());
/// assert!(TimeLimit::from_seconds(600).is_err());
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TimeLimit(u32);

impl TimeLimit {
    /// The shortest limit a lab may set, in seconds.
    pub const SHORTEST: u32 = 10;
    /// The longest limit a lab may set, in seconds.
    pub const LONGEST: u32 = 180;

    /// Accepts a limit between [`Self::SHORTEST`] and [`Self::LONGEST`] seconds.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] for a limit outside that range.
    pub fn from_seconds(seconds: u32) -> Result<Self, InvalidValue> {
        if (Self::SHORTEST..=Self::LONGEST).contains(&seconds) {
            Ok(Self(seconds))
        } else {
            Err(InvalidValue::new(
                "time limit",
                seconds.to_string(),
                "it must be between 10 and 180 seconds",
            ))
        }
    }

    /// The limit in whole seconds.
    #[must_use]
    pub fn seconds(self) -> u32 {
        self.0
    }

    /// The limit as a duration.
    #[must_use]
    pub fn duration(self) -> Duration {
        Duration::from_secs(u64::from(self.0))
    }
}

/// What a grading run produced.
///
/// ```
/// use studio_ports::grading::GradingOutcome;
///
/// let outcome = GradingOutcome::TimedOut { executed: None };
/// assert_eq!(outcome.executed(), None);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GradingOutcome {
    /// The notebook ran to its end and every check reported.
    Checked {
        /// The notebook with the outputs of this run.
        executed: Vec<u8>,
        /// One result per check, in the order `checks.py` defines them.
        checks: Vec<CheckResult>,
    },
    /// The notebook was still running when the time limit passed.
    TimedOut {
        /// The notebook as far as it ran, when the runner could save it.
        executed: Option<Vec<u8>>,
    },
    /// The notebook stopped its kernel, or the checks could not be run.
    Stopped {
        /// The notebook as far as it ran, when the runner could save it.
        executed: Option<Vec<u8>>,
        /// What stopped the run, in words a student can act on.
        reason: String,
    },
}

impl GradingOutcome {
    /// The executed notebook, when the run left one.
    #[must_use]
    pub fn executed(&self) -> Option<&[u8]> {
        match self {
            Self::Checked { executed, .. } => Some(executed),
            Self::TimedOut { executed } | Self::Stopped { executed, .. } => executed.as_deref(),
        }
    }
}

/// The result of one check from `checks.py`.
///
/// ```
/// use studio_ports::grading::CheckResult;
///
/// let check = CheckResult::failed("macro_f1_above_baseline", 3, "macro F1 was 0.61, below 0.78");
/// assert!(!check.passed);
/// assert_eq!(check.points, 3);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult {
    /// The check's name, from its function name in `checks.py`.
    pub name: String,
    /// The points the check is worth.
    pub points: u32,
    /// Whether the check passed.
    pub passed: bool,
    /// Why the check failed; empty when it passed.
    pub message: String,
}

impl CheckResult {
    /// A check that passed.
    #[must_use]
    pub fn passed(name: impl Into<String>, points: u32) -> Self {
        Self {
            name: name.into(),
            points,
            passed: true,
            message: String::new(),
        }
    }

    /// A check that failed, with the reason.
    #[must_use]
    pub fn failed(name: impl Into<String>, points: u32, message: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            points,
            passed: false,
            message: message.into(),
        }
    }
}

/// Why the runner itself could not grade.
///
/// ```
/// use studio_ports::grading::GradingError;
///
/// let error = GradingError::Unavailable("the Docker daemon is not running".to_owned());
/// assert!(error.to_string().contains("tried again"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GradingError {
    /// The container could not be started or read; the run is tried again.
    #[error("the grading runner could not be used ({0}); the run will be tried again")]
    Unavailable(String),
}
