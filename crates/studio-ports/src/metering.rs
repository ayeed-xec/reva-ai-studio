//! Model calls that a plugin makes for a person, counted and held to that person's token budget.
//!
//! The gateway plugin owns usage records and budgets. The chat plugin sends its questions
//! through [`ChatMeter`] instead of calling the inference backend itself, so every answer is
//! counted the same way as the playground, labs and access keys.

use std::time::Duration;

use async_trait::async_trait;
use thiserror::Error;
use uuid::Uuid;

use crate::inference::{ChatRequest, InferenceError, ModelId, Tier, TokenStream};

/// One question asked on a person's behalf.
#[derive(Clone, Debug)]
pub struct MeteredChat {
    /// The person the tokens are counted against.
    pub user: Uuid,
    /// The router tier that answers.
    pub tier: Tier,
    /// The question; its answer limit may be lowered to what the person's budget has left.
    pub request: ChatRequest,
}

/// Why a metered question was not answered.
#[derive(Debug, Error)]
pub enum MeteringError {
    /// The person has used their token budget; the message says when it resets.
    #[error("{message}")]
    OverBudget {
        /// A plain message for the person, naming the budget and its reset time.
        message: String,
        /// How long until the budget resets.
        retry_after: Duration,
    },
    /// The question is too long for the model to read with room left for an answer.
    #[error("{0}")]
    PromptTooLong(String),
    /// The usage records could not be read or written.
    #[error("usage could not be recorded: {0}")]
    Unavailable(String),
    /// The model service refused or failed.
    #[error(transparent)]
    Inference(#[from] InferenceError),
}

/// Answers questions while counting their tokens and holding them to the asker's budget.
///
/// `Context` is the host's per-request state, so the implementation can read the clock,
/// the feature switches and publish notifications.
#[async_trait]
pub trait ChatMeter<Context: Sync>: Send + Sync {
    /// Checks and reserves the asker's budget, asks the model and returns the answer, which
    /// records the tokens it used when it finishes or is dropped.
    async fn chat(
        &self,
        context: &Context,
        chat: MeteredChat,
    ) -> Result<TokenStream, MeteringError>;

    /// The place a new tutoring question would take in the model queue, or `None` when it
    /// would be answered at once.
    async fn queue_place(&self, _context: &Context) -> Result<Option<usize>, MeteringError> {
        Ok(None)
    }

    /// Whether people may use this model: an admin has not turned it off and it is not
    /// someone's private model. Lists of models a plugin offers leave out the rest.
    async fn available(&self, _context: &Context, _model: &ModelId) -> Result<bool, MeteringError> {
        Ok(true)
    }
}
