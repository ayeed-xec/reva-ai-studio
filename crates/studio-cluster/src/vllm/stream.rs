use std::collections::VecDeque;
use std::fmt::Display;
use std::time::Duration;

use futures::stream::{self, Stream, StreamExt};
use studio_ports::inference::{Finish, FinishReason, InferenceError, StreamEvent, TokenStream};

use super::sse::EventDecoder;
use super::wire::{Chunk, Frame, UsageBody};

const END_OF_ANSWER: &str = "[DONE]";
const DRAIN_LIMIT: Duration = Duration::from_secs(1);

pub(super) fn token_stream<S, B, E>(body: S, idle: Duration) -> TokenStream
where
    S: Stream<Item = Result<B, E>> + Send + Unpin + 'static,
    B: AsRef<[u8]>,
    E: Display,
{
    let reading = Reading {
        body,
        idle,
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
    idle: Duration,
    decoder: EventDecoder,
    answer: Answer,
    ready: VecDeque<StreamEvent>,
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
    async fn next_event(&mut self) -> Option<Result<StreamEvent, InferenceError>> {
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
        let next = tokio::time::timeout(self.idle, self.body.next())
            .await
            .map_err(|_| {
                InferenceError::Interrupted(format!("the router sent nothing for {:?}", self.idle))
            })?;
        match next {
            Some(Ok(bytes)) => {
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
                let texts = self.answer.absorb(chunk)?;
                self.ready.extend(texts.into_iter().map(StreamEvent::Token));
                Ok(())
            }
        }
    }

    fn finish(&mut self, then: Phase) -> Result<(), InferenceError> {
        self.phase = then;
        let finish = self.answer.finish()?;
        self.ready.push_back(StreamEvent::Finished(finish));
        Ok(())
    }
}

#[derive(Debug, Default)]
struct Answer {
    reason: Option<FinishReason>,
    usage: Option<UsageBody>,
}

impl Answer {
    fn absorb(&mut self, chunk: Chunk) -> Result<Vec<String>, InferenceError> {
        if chunk.usage.is_some() {
            self.usage = chunk.usage;
        }
        let mut texts = Vec::new();
        for mut choice in chunk.choices {
            texts.extend(choice.take_text());
            if let Some(reason) = choice.finish_reason.as_deref() {
                self.reason = Some(finish_reason(reason)?);
            }
        }
        Ok(texts)
    }

    fn finish(&self) -> Result<Finish, InferenceError> {
        match (self.reason, self.usage) {
            (Some(reason), Some(usage)) => Ok(Finish {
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

fn finish_reason(reason: &str) -> Result<FinishReason, InferenceError> {
    match reason {
        "length" => Ok(FinishReason::Length),
        "abort" => Err(InferenceError::Interrupted(
            "the router aborted the answer".to_owned(),
        )),
        _ => Ok(FinishReason::Stop),
    }
}
