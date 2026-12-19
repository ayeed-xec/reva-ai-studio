use std::num::NonZeroU32;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use std::collections::BTreeMap;
use std::fmt::Display;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use futures::stream::BoxStream;
use futures::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use studio_plugin::{IdempotencyKey, Job, PluginState, PolicyField, UserId};
use studio_ports::inference::{
    ChatMessage, FinishReason, InferenceError, Role, StreamEvent, Tier, ToolFinishReason,
    ToolStreamEvent, Usage,
};
use studio_ports::traces::{ModelTrace, ModelTraces};
use time::OffsetDateTime;
use tokio::time::{Instant, Sleep};
use uuid::Uuid;

use crate::budget::{self, Hold, Period, Windows};
use crate::domain::{
    LabId, NewUsage, Outcome, Priority, RequestKind, Source, tokens_of_characters,
};
use crate::error::GatewayError;
use crate::keys;
use crate::scheduler::Permit;
use crate::store;

static PRUNE_ASKED_ON: AtomicI32 = AtomicI32::new(0);

#[derive(Serialize, Deserialize)]
pub struct PruneUsage;

impl Job for PruneUsage {
    const KIND: &'static str = "gateway.prune_usage";
}

pub const FIRST_TOKEN_WAIT: PolicyField = PolicyField::number(
    "gateway.first_token_wait_seconds",
    "Wait for the first token",
    "How long a request may wait at the model server for the first words of its answer before it is given up. Long prompts wait in the model server's queue while it is busy. Keep it below the 1,800-second read timeout of the proxy in front of the studio.",
    (60, 1740),
    600,
    "seconds",
);

const TOKEN_GAP: Duration = Duration::from_secs(60);

fn first_token_wait(state: &PluginState) -> Duration {
    let seconds = state.policy().number(&FIRST_TOKEN_WAIT);
    Duration::from_secs(u64::try_from(seconds).unwrap_or_default())
}

pub struct Draft {
    pub state: PluginState,
    pub id: Uuid,
    pub user: UserId,
    pub lab: Option<LabId>,
    pub priority: Option<Priority>,
    pub model: String,
    pub kind: RequestKind,
    pub source: Source,
    pub tier: Option<Tier>,
    pub access_key: Option<Uuid>,
    pub hold: Option<Hold>,
    pub requested: Option<NonZeroU32>,
    pub granted: Option<NonZeroU32>,
    pub prompt_estimate: u32,
    pub arrived: Instant,
    pub at: OffsetDateTime,
    pub trace: Trace,
}

pub struct Trace {
    sink: Arc<dyn ModelTraces>,
    prompt: Option<String>,
    completion: Option<String>,
    error: Option<String>,
}

impl Trace {
    pub fn new(sink: &Arc<dyn ModelTraces>, prompt: impl FnOnce() -> String) -> Self {
        let content = sink.enabled() && sink.captures_content();
        Self {
            sink: Arc::clone(sink),
            prompt: content.then(prompt),
            completion: content.then(String::new),
            error: None,
        }
    }
}

pub fn chat_prompt(messages: &[ChatMessage]) -> String {
    serde_json::Value::Array(
        messages
            .iter()
            .map(|message| {
                serde_json::json!({
                    "role": match message.role {
                        Role::System => "system",
                        Role::User => "user",
                        Role::Assistant => "assistant",
                    },
                    "content": message.content,
                })
            })
            .collect(),
    )
    .to_string()
}

fn label(value: impl Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

#[derive(Clone, Copy)]
struct Measured {
    outcome: Outcome,
    usage: Usage,
    queue_wait: Duration,
    first_token: Option<Duration>,
}

impl Draft {
    #[must_use]
    pub fn because(mut self, error: &impl Display) -> Self {
        self.trace.error = Some(error.to_string());
        self
    }

    pub fn ended<E: Display>(self, outcome: Outcome, queue_wait: Duration, error: E) -> E {
        self.because(&error).unanswered(outcome, queue_wait);
        error
    }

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
        let duration = self.arrived.elapsed();
        let trace = self.trace.sink.enabled().then(|| {
            (
                Arc::clone(&self.trace.sink),
                ModelTrace {
                    id: self.id,
                    user: self.user.as_uuid(),
                    role: None,
                    cohort: None,
                    source: label(self.source),
                    kind: match self.kind {
                        RequestKind::Chat => "chat",
                        RequestKind::Embedding => "embedding",
                    }
                    .to_owned(),
                    model: self.model.clone(),
                    tier: self.tier,
                    at: self.at,
                    duration,
                    queue_wait: measured.queue_wait,
                    first_token: measured.first_token,
                    prompt_tokens: measured.usage.prompt_tokens,
                    completion_tokens: measured.usage.completion_tokens,
                    outcome: label(measured.outcome),
                    error: self.trace.error,
                    attachments: Vec::new(),
                    prompt: self.trace.prompt,
                    completion: self.trace.completion,
                },
            )
        });
        let windows = Windows::at(self.at);
        let hold = self.hold.unwrap_or_default();
        let usage = NewUsage {
            id: self.id,
            user: self.user,
            lab: self.lab,
            priority: self.priority,
            source: self.source,
            tier: self.tier,
            access_key: self.access_key,
            day: windows.day,
            month: windows.month,
            reserved_day: hold.reserved(Period::Day),
            reserved_month: hold.reserved(Period::Month),
            model: self.model,
            kind: self.kind,
            outcome: measured.outcome,
            requested_completion_tokens: self.requested,
            granted_completion_tokens: self.granted,
            prompt_tokens: measured.usage.prompt_tokens,
            completion_tokens: measured.usage.completion_tokens,
            queue_wait_ms: millis(measured.queue_wait),
            first_token_ms: measured.first_token.map(millis),
            duration_ms: millis(duration),
            at: self.at,
        };
        let state = self.state;
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn(async move {
                    if let Err(error) = settle(&state, &usage, &hold, windows).await {
                        tracing::warn!(%error, request = %usage.id, "a gateway usage row could not be written");
                    }
                    if let Some((sink, trace)) = trace {
                        sink.record(trace);
                    }
                });
            }
            Err(error) => {
                tracing::warn!(%error, request = %usage.id, "a gateway usage row was dropped outside the runtime");
            }
        }
    }
}

async fn settle(
    state: &PluginState,
    usage: &NewUsage,
    hold: &Hold,
    windows: Windows,
) -> Result<(), GatewayError> {
    let mut transaction = state.db.pool().begin().await?;
    let totals = store::insert_usage(&mut *transaction, usage).await?;
    keys::store::count_usage(&mut *transaction, usage).await?;
    transaction.commit().await?;
    if !hold.rules.is_empty() {
        let totals: BTreeMap<Period, budget::Spend> = totals
            .into_iter()
            .map(|total| (total.period, total.spend))
            .collect();
        budget::warn_crossed(state, usage.user, hold, &totals, windows, state.clock.now()).await?;
    }
    ask_for_pruning(state, windows).await;
    Ok(())
}

async fn ask_for_pruning(state: &PluginState, windows: Windows) {
    let day = windows.day.to_julian_day();
    if PRUNE_ASKED_ON.swap(day, Ordering::Relaxed) == day {
        return;
    }
    let Ok(key) = IdempotencyKey::new(format!("gateway-prune-usage-{}", windows.day)) else {
        return;
    };
    if let Err(error) = state.jobs.enqueue(&PruneUsage, &key).await {
        tracing::warn!(%error, "the usage pruning job could not be queued");
    }
}

fn millis(duration: Duration) -> u32 {
    u32::try_from(duration.as_millis()).unwrap_or(u32::MAX)
}

pub trait Metered {
    fn ending(&self) -> Option<(Outcome, Usage)>;

    fn traced(&self, completion: &mut String);

    fn characters(&self) -> u32;
}

fn characters_of(text: &str) -> u32 {
    u32::try_from(text.chars().count()).unwrap_or(u32::MAX)
}

impl Metered for StreamEvent {
    fn ending(&self) -> Option<(Outcome, Usage)> {
        match self {
            Self::Token(_) => None,
            Self::Finished(finish) => Some((
                match finish.reason {
                    FinishReason::Stop => Outcome::Completed,
                    FinishReason::Length => Outcome::CutShort,
                },
                finish.usage,
            )),
        }
    }

    fn traced(&self, completion: &mut String) {
        if let Self::Token(text) = self {
            completion.push_str(text);
        }
    }

    fn characters(&self) -> u32 {
        match self {
            Self::Token(text) => characters_of(text),
            Self::Finished(_) => 0,
        }
    }
}

impl Metered for ToolStreamEvent {
    fn ending(&self) -> Option<(Outcome, Usage)> {
        match self {
            Self::Token(_) | Self::Reasoning(_) | Self::ToolCall(_) => None,
            Self::Finished(finish) => Some((
                match finish.reason {
                    ToolFinishReason::Stop
                    | ToolFinishReason::ToolCalls
                    | ToolFinishReason::StopSequence => Outcome::Completed,
                    ToolFinishReason::Length => Outcome::CutShort,
                },
                finish.usage,
            )),
        }
    }

    fn traced(&self, completion: &mut String) {
        match self {
            Self::Token(text) => completion.push_str(text),
            Self::ToolCall(piece) => {
                if let Some(name) = &piece.name {
                    if !completion.is_empty() {
                        completion.push('\n');
                    }
                    completion.push_str("[tool call ");
                    completion.push_str(name);
                    completion.push_str("] ");
                }
                completion.push_str(&piece.arguments);
            }
            Self::Reasoning(_) | Self::Finished(_) => {}
        }
    }

    fn characters(&self) -> u32 {
        match self {
            Self::Token(text) | Self::Reasoning(text) => characters_of(text),
            Self::ToolCall(piece) => piece
                .name
                .as_deref()
                .map_or(0, characters_of)
                .saturating_add(characters_of(&piece.arguments)),
            Self::Finished(_) => 0,
        }
    }
}

pub struct MeteredStream<E = StreamEvent> {
    tokens: BoxStream<'static, Result<E, InferenceError>>,
    permit: Option<Permit>,
    draft: Option<Draft>,
    queue_wait: Duration,
    first_token: Option<Duration>,
    streamed: u32,
    characters: u32,
    patience: Patience,
}

impl<E> MeteredStream<E> {
    pub fn new(
        tokens: BoxStream<'static, Result<E, InferenceError>>,
        permit: Option<Permit>,
        draft: Draft,
        queue_wait: Duration,
    ) -> Self {
        let first_token_wait = first_token_wait(&draft.state);
        Self {
            tokens,
            permit,
            draft: Some(draft),
            queue_wait,
            first_token: None,
            streamed: 0,
            characters: 0,
            patience: Patience::new(first_token_wait, TOKEN_GAP),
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
                completion_tokens: self.streamed.max(tokens_of_characters(self.characters)),
            });
            draft.record(Measured {
                outcome,
                usage,
                queue_wait: self.queue_wait,
                first_token: self.first_token,
            });
        }
    }
}

impl<E: Metered> MeteredStream<E> {
    fn observe(&mut self, event: &Result<E, InferenceError>) {
        match event {
            Ok(event) => {
                if let Some((outcome, usage)) = event.ending() {
                    self.settle(outcome, Some(usage));
                    return;
                }
                if let Some(completion) = self
                    .draft
                    .as_mut()
                    .and_then(|draft| draft.trace.completion.as_mut())
                {
                    event.traced(completion);
                }
                if self.first_token.is_none() {
                    self.first_token = self.draft.as_ref().map(|draft| draft.arrived.elapsed());
                }
                self.streamed = self.streamed.saturating_add(1);
                self.characters = self.characters.saturating_add(event.characters());
                self.patience.heard();
            }
            Err(error) => {
                if let Some(draft) = self.draft.as_mut() {
                    draft.trace.error = Some(error.to_string());
                }
                self.settle(Outcome::Failed, None);
            }
        }
    }

    fn interrupted(&mut self, reason: String) -> Poll<Option<Result<E, InferenceError>>> {
        let event = Err(InferenceError::Interrupted(reason));
        self.observe(&event);
        Poll::Ready(Some(event))
    }
}

impl<E: Metered> Stream for MeteredStream<E> {
    type Item = Result<E, InferenceError>;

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
            Poll::Pending => match self.patience.run_out(context) {
                Some(reason) => self.interrupted(reason),
                None => Poll::Pending,
            },
        }
    }
}

struct Patience {
    first_token: Duration,
    gap: Duration,
    heard: bool,
    timer: Pin<Box<Sleep>>,
}

impl Patience {
    fn new(first_token: Duration, gap: Duration) -> Self {
        Self {
            first_token,
            gap,
            heard: false,
            timer: Box::pin(tokio::time::sleep(first_token)),
        }
    }

    fn heard(&mut self) {
        self.heard = true;
        let gap = self.gap;
        self.timer.as_mut().reset(Instant::now() + gap);
    }

    fn run_out(&mut self, context: &mut Context<'_>) -> Option<String> {
        if self.timer.as_mut().poll(context).is_pending() {
            return None;
        }
        Some(if self.heard {
            format!("no text arrived for {} seconds", self.gap.as_secs())
        } else {
            format!(
                "the model server did not start the answer within {} seconds",
                self.first_token.as_secs()
            )
        })
    }
}

impl<E> Drop for MeteredStream<E> {
    fn drop(&mut self) {
        self.settle(Outcome::Cancelled, None);
    }
}

#[cfg(test)]
mod tests {
    use std::future::poll_fn;

    use studio_plugin::PolicyKind;

    use super::*;

    fn waited(patience: &mut Patience) -> impl Future<Output = String> + '_ {
        poll_fn(|context| match patience.run_out(context) {
            Some(reason) => Poll::Ready(reason),
            None => Poll::Pending,
        })
    }

    fn checked(patience: &mut Patience) -> Option<String> {
        patience.run_out(&mut Context::from_waker(std::task::Waker::noop()))
    }

    #[test]
    fn the_first_token_wait_defaults_to_ten_minutes_inside_the_proxy_timeout() {
        assert_eq!(FIRST_TOKEN_WAIT.key, "gateway.first_token_wait_seconds");
        assert!(matches!(
            FIRST_TOKEN_WAIT.kind,
            PolicyKind::Number {
                min: 60,
                max: 1740,
                default: 600,
                ..
            }
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn a_queued_request_waits_the_first_token_wait_and_not_the_gap() {
        let mut patience = Patience::new(Duration::from_secs(600), Duration::from_secs(60));

        tokio::time::advance(Duration::from_secs(599)).await;
        let still_waiting = checked(&mut patience);
        let reason = waited(&mut patience).await;

        assert_eq!(still_waiting, None);
        assert_eq!(
            reason,
            "the model server did not start the answer within 600 seconds"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn once_text_streams_a_silence_longer_than_the_gap_ends_the_answer() {
        let mut patience = Patience::new(Duration::from_secs(600), Duration::from_secs(60));

        tokio::time::advance(Duration::from_secs(300)).await;
        patience.heard();
        tokio::time::advance(Duration::from_secs(59)).await;
        let inside_the_gap = checked(&mut patience);
        patience.heard();
        tokio::time::advance(Duration::from_secs(59)).await;
        let after_more_text = checked(&mut patience);
        let started = Instant::now();
        let reason = waited(&mut patience).await;

        assert_eq!(inside_the_gap, None);
        assert_eq!(after_more_text, None);
        assert_eq!(started.elapsed(), Duration::from_secs(1));
        assert_eq!(reason, "no text arrived for 60 seconds");
    }
}
