mod store;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_ports::experiments::{
    AiHelpLevel, ExperimentBrief, ExperimentTitle, Experiments, ExperimentsError,
    NotebookAiDefaults,
};
use studio_ports::roster::BatchId;
use uuid::Uuid;

pub struct LabExperiments {
    pool: PgPool,
}

impl LabExperiments {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn unread(error: &sqlx::Error) -> ExperimentsError {
    ExperimentsError(error.to_string())
}

fn level(key: &str) -> AiHelpLevel {
    AiHelpLevel::parse(key).unwrap_or(AiHelpLevel::Off)
}

#[async_trait]
impl Experiments for LabExperiments {
    async fn brief(&self, experiment: Uuid) -> Result<Option<ExperimentBrief>, ExperimentsError> {
        Ok(store::brief(&self.pool, experiment)
            .await
            .map_err(|error| unread(&error))?
            .map(|row| ExperimentBrief {
                title: row.title,
                aim: row.aim,
                instructions: row.instructions,
                required_names: row.required_names.0,
                help: level(&row.ai_help),
                batches: row.batches.into_iter().map(BatchId::from_uuid).collect(),
            }))
    }

    async fn of_batch(&self, batch: BatchId) -> Result<Vec<ExperimentTitle>, ExperimentsError> {
        Ok(store::of_batch(&self.pool, batch.as_uuid())
            .await
            .map_err(|error| unread(&error))?
            .into_iter()
            .map(|(id, title)| ExperimentTitle { id, title })
            .collect())
    }

    async fn notebook_ai_defaults(&self) -> Result<NotebookAiDefaults, ExperimentsError> {
        let saved = store::planner_settings(&self.pool)
            .await
            .map_err(|error| unread(&error))?;
        let defaults = NotebookAiDefaults::default();
        Ok(saved.map_or(defaults, |value| NotebookAiDefaults {
            help: value
                .get("aiHelpDefault")
                .and_then(serde_json::Value::as_str)
                .and_then(AiHelpLevel::parse)
                .unwrap_or(defaults.help),
            mark_ai_cells: value
                .get("markAiCells")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(defaults.mark_ai_cells),
        }))
    }
}
