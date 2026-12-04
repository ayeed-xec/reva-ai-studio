//! Traces of model calls, sent to an observability service such as Langfuse.

use std::time::Duration;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::inference::Tier;

/// One model call, from the moment it arrived until it was answered, refused or cut off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelTrace {
    /// The usage record's id, also the trace id.
    pub id: Uuid,
    /// The studio's id of the person; never an e-mail address or a name.
    pub user: Uuid,
    /// The person's role keys, comma separated.
    pub role: Option<String>,
    /// The person's batch names, comma separated.
    pub cohort: Option<String>,
    /// Where the call came from: `chat`, `playground`, `lab`, `api_key` or `embeddings`.
    pub source: String,
    /// What was asked for: chat or embedding.
    pub kind: String,
    /// The model the call named.
    pub model: String,
    /// The router tier that answered.
    pub tier: Option<Tier>,
    /// When the call arrived.
    pub at: OffsetDateTime,
    /// From arrival to the last token or the refusal.
    pub duration: Duration,
    /// Time spent waiting for a turn.
    pub queue_wait: Duration,
    /// From arrival to the first token.
    pub first_token: Option<Duration>,
    /// Tokens in the prompt.
    pub prompt_tokens: u32,
    /// Tokens in the answer.
    pub completion_tokens: u32,
    /// `completed`, `cut_short`, `failed`, `cancelled` or `refused`.
    pub outcome: String,
    /// Why the call failed or was refused.
    pub error: Option<String>,
    /// The kinds of the files attached to the question.
    pub attachments: Vec<String>,
    /// The prompt as JSON, when content capture is on.
    pub prompt: Option<String>,
    /// The answer text, when content capture is on.
    pub completion: Option<String>,
}

/// Where model-call traces go. `record` must return at once and never fail the call.
pub trait ModelTraces: Send + Sync {
    /// Whether traces are wanted at all.
    fn enabled(&self) -> bool;
    /// Whether prompt and answer text may be kept.
    fn captures_content(&self) -> bool;
    /// Hands one trace over; it may be sampled out or dropped.
    fn record(&self, trace: ModelTrace);
}

/// Sends nothing.
pub struct NoTraces;

impl ModelTraces for NoTraces {
    fn enabled(&self) -> bool {
        false
    }

    fn captures_content(&self) -> bool {
        false
    }

    fn record(&self, _trace: ModelTrace) {}
}
