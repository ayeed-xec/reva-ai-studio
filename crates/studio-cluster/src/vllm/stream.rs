use std::collections::VecDeque;
use std::fmt::Display;
use std::time::Duration;

use futures::stream::{self, Stream, StreamExt};
use studio_ports::inference::{
    Finish, FinishReason, InferenceError, StreamEvent, TokenStream, ToolFinish, ToolFinishReason,
    ToolStreamEvent, ToolTokenStream,
};

use super::config::RouterTimeouts;
use super::sse::EventDecoder;
use super::wire::{Chunk, Frame, UsageBody};

const END_OF_ANSWER: &str = "[DONE]";
const DRAIN_LIMIT: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Waits {
    pub(super) first: Duration,
    pub(super) gap: Duration,
}

impl From<RouterTimeouts> for Waits {
    fn from(timeouts: RouterTimeouts) -> Self {
        Self {
            first: timeouts.first_token,
            gap: timeouts.idle,
        }
    }
}

pub(super) fn token_stream<S, B, E>(body: S, waits: Waits) -> TokenStream
where
    S: Stream<Item = Result<B, E>> + Send + Unpin + 'static,
    B: AsRef<[u8]> + Send + 'static,
    E: Display + Send + 'static,
{
    tool_token_stream(body, waits)
        .filter_map(|event| async move {
            match event {
                Ok(ToolStreamEvent::Token(text)) => Some(Ok(StreamEvent::Token(text))),
                Ok(ToolStreamEvent::ToolCall(_) | ToolStreamEvent::Reasoning(_)) => None,
                Ok(ToolStreamEvent::Finished(finish)) => Some(Ok(StreamEvent::Finished(Finish {
                    reason: match finish.reason {
                        ToolFinishReason::Length => FinishReason::Length,
                        ToolFinishReason::Stop
                        | ToolFinishReason::ToolCalls
                        | ToolFinishReason::StopSequence => FinishReason::Stop,
                    },
                    usage: finish.usage,
                }))),
                Err(error) => Some(Err(error)),
            }
        })
        .boxed()
}

pub(super) fn tool_token_stream<S, B, E>(body: S, waits: Waits) -> ToolTokenStream
where
    S: Stream<Item = Result<B, E>> + Send + Unpin + 'static,
    B: AsRef<[u8]> + Send + 'static,
    E: Display + Send + 'static,
{
    let reading = Reading {
        body,
        waits,
        heard: false,
        decoder: EventDecoder::default(),
        answer: Answer::default(),
        ready: VecDeque::new(),
        failure: None,
        phase: Phase::Reading,
    };
    stream::unfold(reading, |mut reading| async move {
        let event = reading.next_event().await?;
        Some((event, reading))
    })
    .boxed()
}

struct Reading<S> {
    body: S,
    waits: Waits,
    heard: bool,
    decoder: EventDecoder,
    answer: Answer,
    ready: VecDeque<ToolStreamEvent>,
    failure: Option<InferenceError>,
    phase: Phase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Reading,
    Draining,
    Done,
}

impl<S, B, E> Reading<S>
where
    S: Stream<Item = Result<B, E>> + Unpin,
    B: AsRef<[u8]>,
    E: Display,
{
    async fn next_event(&mut self) -> Option<Result<ToolStreamEvent, InferenceError>> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Some(Ok(event));
            }
            if let Some(failure) = self.failure.take() {
                return Some(Err(failure));
            }
            match self.phase {
                Phase::Reading => {
                    if let Err(failure) = self.read().await {
                        self.phase = Phase::Done;
                        self.failure = Some(failure);
                    }
                }
                Phase::Draining => {
                    self.drain().await;
                    self.phase = Phase::Done;
                }
                Phase::Done => return None,
            }
        }
    }

    async fn drain(&mut self) {
        let rest = async { while let Some(Ok(_)) = self.body.next().await {} };
        let _ = tokio::time::timeout(DRAIN_LIMIT, rest).await;
    }

    async fn read(&mut self) -> Result<(), InferenceError> {
        let wait = if self.heard {
            self.waits.gap
        } else {
            self.waits.first
        };
        let next = tokio::time::timeout(wait, self.body.next())
            .await
            .map_err(|_| {
                InferenceError::Interrupted(if self.heard {
                    format!("the router sent nothing for {wait:?}")
                } else {
                    format!("the router started no answer within {wait:?}")
                })
            })?;
        match next {
            Some(Ok(bytes)) => {
                self.heard = true;
                for data in self.decoder.push(bytes.as_ref()) {
                    if data == END_OF_ANSWER {
                        return self.finish(Phase::Draining);
                    }
                    self.accept(&data)?;
                }
                Ok(())
            }
            Some(Err(error)) => Err(InferenceError::Interrupted(format!(
                "the connection to the router broke: {error}"
            ))),
            None => self.finish(Phase::Done),
        }
    }

    fn accept(&mut self, data: &str) -> Result<(), InferenceError> {
        let frame = serde_json::from_str::<Frame>(data).map_err(|error| {
            InferenceError::Interrupted(format!("the router sent an unreadable chunk: {error}"))
        })?;
        match frame {
            Frame::Failure(body) => Err(InferenceError::Interrupted(body.into_message())),
            Frame::Chunk(chunk) => {
                let events = self.answer.absorb(chunk)?;
                self.ready.extend(events);
                Ok(())
            }
        }
    }

    fn finish(&mut self, then: Phase) -> Result<(), InferenceError> {
        self.phase = then;
        let finish = self.answer.finish()?;
        self.ready.push_back(ToolStreamEvent::Finished(finish));
        Ok(())
    }
}

#[derive(Debug, Default)]
struct Answer {
    reason: Option<ToolFinishReason>,
    usage: Option<UsageBody>,
}

impl Answer {
    fn absorb(&mut self, chunk: Chunk) -> Result<Vec<ToolStreamEvent>, InferenceError> {
        if chunk.usage.is_some() {
            self.usage = chunk.usage;
        }
        let mut events = Vec::new();
        for mut choice in chunk.choices {
            events.extend(choice.take_reasoning().map(ToolStreamEvent::Reasoning));
            events.extend(choice.take_text().map(ToolStreamEvent::Token));
            events.extend(
                choice
                    .take_calls()
                    .into_iter()
                    .map(ToolStreamEvent::ToolCall),
            );
            if let Some(reason) = choice.finish_reason.as_deref() {
                self.reason = Some(finish_reason(reason, choice.stopped_at_a_sequence())?);
            }
        }
        Ok(events)
    }

    fn finish(&self) -> Result<ToolFinish, InferenceError> {
        match (self.reason, self.usage) {
            (Some(reason), Some(usage)) => Ok(ToolFinish {
                reason,
                usage: usage.into(),
            }),
            (None, _) => Err(InferenceError::Interrupted(
                "the router closed the answer before the model finished it".to_owned(),
            )),
            (Some(_), None) => Err(InferenceError::Interrupted(
                "the router ended the answer without reporting its token usage".to_owned(),
            )),
        }
    }
}

fn finish_reason(reason: &str, at_a_sequence: bool) -> Result<ToolFinishReason, InferenceError> {
    match reason {
        "stop" if at_a_sequence => Ok(ToolFinishReason::StopSequence),
        "length" => Ok(ToolFinishReason::Length),
        "tool_calls" => Ok(ToolFinishReason::ToolCalls),
        "abort" => Err(InferenceError::Interrupted(
            "the router aborted the answer".to_owned(),
        )),
        _ => Ok(ToolFinishReason::Stop),
    }
}
