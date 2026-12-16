//! What the notebook AI may know about a lab experiment, for plugins that do not own labs.
//!
//! [`ExperimentBrief`] has no field for the mentor's solution or hidden checks, so nothing
//! read through [`Experiments`] can carry them into a prompt.

use async_trait::async_trait;
use thiserror::Error;
use uuid::Uuid;

use crate::roster::BatchId;

/// How much the notebook AI may help with an experiment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiHelpLevel {
    /// All actions, including proposed code.
    #[default]
    Full,
    /// Hints and explanations only, never code.
    Hints,
    /// No AI help.
    Off,
}

/// The parts of an experiment a student may see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExperimentBrief {
    /// The experiment title.
    pub title: String,
    /// What the experiment is for.
    pub aim: String,
    /// The instructions or pseudocode given to students.
    pub instructions: String,
    /// Function and result names the student must define.
    pub required_names: Vec<String>,
    /// How much the notebook AI may help.
    pub help: AiHelpLevel,
    /// The batches the experiment's lab version is published to.
    pub batches: Vec<BatchId>,
}

/// An experiment published to a batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExperimentTitle {
    /// The experiment id.
    pub id: Uuid,
    /// The experiment title.
    pub title: String,
}

/// The platform defaults for the notebook AI; hints only when nothing is configured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotebookAiDefaults {
    /// The help level used when no experiment is named.
    pub help: AiHelpLevel,
    /// Whether accepted AI code is marked in the notebook.
    pub mark_ai_cells: bool,
}

impl AiHelpLevel {
    /// The level's stored name: `full`, `hints` or `off`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Hints => "hints",
            Self::Off => "off",
        }
    }

    /// The level with this stored name.
    #[must_use]
    pub fn parse(key: &str) -> Option<Self> {
        [Self::Full, Self::Hints, Self::Off]
            .into_iter()
            .find(|level| level.key() == key)
    }
}

impl Default for NotebookAiDefaults {
    fn default() -> Self {
        Self {
            help: AiHelpLevel::Hints,
            mark_ai_cells: true,
        }
    }
}

/// Why experiments could not be read.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("experiments could not be read, try again: {0}")]
pub struct ExperimentsError(pub String);

/// Reads experiments without their solutions or checks.
#[async_trait]
pub trait Experiments: Send + Sync {
    /// The brief of one experiment, or `None` when there is no such experiment.
    async fn brief(&self, experiment: Uuid) -> Result<Option<ExperimentBrief>, ExperimentsError>;

    /// The experiments published to a batch.
    async fn of_batch(&self, batch: BatchId) -> Result<Vec<ExperimentTitle>, ExperimentsError>;

    /// The platform defaults for the notebook AI.
    async fn notebook_ai_defaults(&self) -> Result<NotebookAiDefaults, ExperimentsError>;

    /// Whether `experiment` is a section of a lab notebook `student` has opened,
    /// limited to the notebook of `lab` when one is named.
    async fn in_notebook_of(
        &self,
        student: Uuid,
        lab: Option<Uuid>,
        experiment: Uuid,
    ) -> Result<bool, ExperimentsError>;
}

/// Experiments for a host with no labs: none exist and the defaults apply.
pub struct NoExperiments;

#[async_trait]
impl Experiments for NoExperiments {
    async fn brief(&self, _experiment: Uuid) -> Result<Option<ExperimentBrief>, ExperimentsError> {
        Ok(None)
    }

    async fn of_batch(&self, _batch: BatchId) -> Result<Vec<ExperimentTitle>, ExperimentsError> {
        Ok(Vec::new())
    }

    async fn notebook_ai_defaults(&self) -> Result<NotebookAiDefaults, ExperimentsError> {
        Ok(NotebookAiDefaults::default())
    }

    async fn in_notebook_of(
        &self,
        _student: Uuid,
        _lab: Option<Uuid>,
        _experiment: Uuid,
    ) -> Result<bool, ExperimentsError> {
        Ok(false)
    }
}
