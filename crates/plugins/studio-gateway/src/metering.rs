use std::num::NonZeroU32;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use futures::{Stream, StreamExt};
use sqlx::PgPool;
use studio_plugin::UserId;
use studio_ports::inference::{FinishReason, InferenceError, StreamEvent, TokenStream, Usage};
use time::OffsetDateTime;
use tokio::time::{Instant, Sleep};
use uuid::Uuid;

use crate::domain::NewUsage;
use crate::domain::{LabId, Outcome, Priority, RequestKind};
use crate::scheduler::Permit;
use crate::store;

const IDLE_LIMIT: Duration = Duration::from_secs(60);

pub struct Draft {
    pub pool: PgPool,
    pub id: Uuid,
    pub user: UserId,
    pub lab: Option<LabId>,
    pub priority: Priority,
    pub model: String,
    pub kind: RequestKind,
    pub requested: Option<NonZeroU32>,
    pub granted: Option<NonZeroU32>,
    pub prompt_estimate: u32,
    pub arrived: Instant,
    pub at: OffsetDateTime,
}

#[derive(Clone, Copy)]
struct Measured {
    outcome: Outcome,
    usage: Usage,
    queue_wait: Duration,
    first_token: Option<Duration>,
}

impl Draft {
    pub fn unanswered(self, outcome: Outcome, queue_wait: Duration) {
        let usage = Usage {
            prompt_tokens: self.prompt_estimate,
            completion_tokens: 0,
        };
        self.record(Measured {
            outcome,
            usage,
            queue_wait,
            first_token: None,
        });
    }

    pub fn answered(self, prompt_tokens: u32, queue_wait: Duration) {
        self.record(Measured {
            outcome: Outcome::Completed,
            usage: Usage {
                prompt_tokens,
                completion_tokens: 0,
            },
            queue_wait,
            first_token: None,
        });
    }

    fn record(self, measured: Measured) {
        let usage = NewUsage {
            id: self.id,
            user: self.user,
            lab: self.lab,
            priority: self.priority,
            model: self.model,
            kind: self.kind,
            outcome: measured.outcome,
            requested_completion_tokens: self.requested,
            granted_completion_tokens: self.granted,
            prompt_tokens: measured.usage.prompt_tokens,
            completion_tokens: measured.usage.completion_tokens,
            queue_wait_ms: millis(measured.queue_wait),
            first_token_ms: measured.first_token.map(millis),
            duration_ms: millis(self.arrived.elapsed()),
            at: self.at,
        };
        let pool = self.pool;
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn(async move {
                    if let Err(error) = store::insert_usage(&pool, &usage).await {
                        tracing::warn!(%error, request = %usage.id, "a gateway usage row could not be written");
                    }
                });
            }
            Err(error) => {
                tracing::warn!(%error, request = %usage.id, "a gateway usage row was dropped outside the runtime");
            }
        }
    }
}

fn millis(duration: Duration) -> u32 {
    u32::try_from(duration.as_millis()).unwrap_or(u32::MAX)
}

pub struct MeteredStream {
    tokens: TokenStream,
    permit: Option<Permit>,
    draft: Option<Draft>,
    queue_wait: Duration,
    first_token: Option<Duration>,
    streamed: u32,
    idle: Pin<Box<Sleep>>,
}

impl MeteredStream {
    pub fn new(tokens: TokenStream, permit: Permit, draft: Draft, queue_wait: Duration) -> Self {
        Self {
            tokens,
            permit: Some(permit),
            draft: Some(draft),
            queue_wait,
            first_token: None,
            streamed: 0,
            idle: Box::pin(tokio::time::sleep(IDLE_LIMIT)),
        }
    }

    pub fn queue_wait(&self) -> Duration {
        self.queue_wait
    }

    fn settle(&mut self, outcome: Outcome, usage: Option<Usage>) {
        self.permit = None;
        if let Some(draft) = self.draft.take() {
            let usage = usage.unwrap_or(Usage {
                prompt_tokens: draft.prompt_estimate,
                completion_tokens: self.streamed,
            });
            draft.record(Measured {
                outcome,
                usage,
                queue_wait: self.queue_wait,
                first_token: self.first_token,
            });
        }
    }

    fn observe(&mut self, event: &Result<StreamEvent, InferenceError>) {
        match event {
            Ok(StreamEvent::Token(_)) => {
                if self.first_token.is_none() {
                    self.first_token = self.draft.as_ref().map(|draft| draft.arrived.elapsed());
                }
                self.streamed = self.streamed.saturating_add(1);
                self.idle.as_mut().reset(Instant::now() + IDLE_LIMIT);
            }
            Ok(StreamEvent::Finished(finish)) => {
                let outcome = match finish.reason {
                    FinishReason::Stop => Outcome::Completed,
                    FinishReason::Length => Outcome::CutShort,
                };
                self.settle(outcome, Some(finish.usage));
            }
            Err(_) => self.settle(Outcome::Failed, None),
        }
    }

    fn interrupted(&mut self, reason: String) -> Poll<Option<Result<StreamEvent, InferenceError>>> {
        let event = Err(InferenceError::Interrupted(reason));
        self.observe(&event);
        Poll::Ready(Some(event))
    }
}

impl Stream for MeteredStream {
    type Item = Result<StreamEvent, InferenceError>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.draft.is_none() {
            return Poll::Ready(None);
        }
        match self.tokens.poll_next_unpin(context) {
            Poll::Ready(Some(event)) => {
                self.observe(&event);
                Poll::Ready(Some(event))
            }
            Poll::Ready(None) => self
                .interrupted("the model service closed the answer before finishing it".to_owned()),
            Poll::Pending if self.idle.as_mut().poll(context).is_ready() => self.interrupted(
                format!("no text arrived for {} seconds", IDLE_LIMIT.as_secs()),
            ),
            Poll::Pending => Poll::Pending,
        }
    }
}

impl Drop for MeteredStream {
    fn drop(&mut self) {
        self.settle(Outcome::Cancelled, None);
    }
}
