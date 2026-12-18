use std::fmt::Write as _;
use std::future::Future;
use std::num::NonZeroU32;

use serde::Serialize;
use studio_plugin::PolicyField;
use studio_ports::inference::{ChatMessage, Role};

pub(crate) const COMPACT_AT: PolicyField = PolicyField::number(
    "chat.compact_at_tokens",
    "Summarize a chat past this many tokens",
    "When what one AI chat sends to the model grows past this, its older turns are sent as one short summary and only the latest turns word for word. The whole chat stays saved and readable. Each summary is one extra model call, counted in the person's usage. A chat is never sent more than about three quarters of what the model reads at once, whatever this says.",
    (8_192, 1_048_576),
    65_536,
    "tokens",
);

pub(crate) const SUMMARY_TOKENS: NonZeroU32 = NonZeroU32::MIN.saturating_add(4095);
const CHARACTERS_PER_TOKEN: u32 = 4;
const RECENT_SHARE: u32 = 8;
const SUMMARIZER: &str = "You condense the earlier part of a conversation between a person at REVA University and an AI assistant, so the conversation can carry on without its full text. Write notes of at most about 1,500 words under these headings: Facts, Decisions, Code and files, Open questions. Keep every fact and figure the person gave or the assistant established, every decision or conclusion reached, the person's goal and preferences, and every question still open or unanswered. Keep code, commands, file names, function names and error messages exactly, quoting short ones in full and naming what longer ones did. If an earlier summary is given, carry everything in it forward that still holds. Leave out greetings and repetition, and add nothing that is not in the conversation.";
const SUMMARY_LEAD: &str = "The earlier part of this conversation is no longer shown word for word. This is a summary of it:";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Summary {
    pub(crate) turns: u32,
    #[serde(rename = "summary")]
    pub(crate) text: String,
}

#[derive(Debug)]
pub(crate) enum Step {
    Ready(Vec<ChatMessage>),
    Summarize(Compaction),
}

#[derive(Debug)]
pub(crate) struct Compaction {
    turns: u32,
    previous: Option<String>,
    covered: Vec<ChatMessage>,
    system: String,
    kept: Vec<ChatMessage>,
    fallback: Vec<ChatMessage>,
}

pub(crate) fn tokens(text: &str) -> u32 {
    u32::try_from(text.chars().count())
        .unwrap_or(u32::MAX)
        .div_ceil(CHARACTERS_PER_TOKEN)
}

fn size(messages: &[ChatMessage]) -> u32 {
    messages
        .iter()
        .map(|message| tokens(&message.content))
        .fold(0, u32::saturating_add)
}

pub(crate) fn limit(setting: i64, context: Option<NonZeroU32>, answer: NonZeroU32) -> u32 {
    let setting = u32::try_from(setting.max(1)).unwrap_or(u32::MAX);
    context.map_or(setting, |context| {
        let room = context
            .get()
            .saturating_sub(answer.get())
            .saturating_sub(SUMMARY_TOKENS.get());
        setting.min(room / 4 * 3)
    })
}

fn openings(messages: &[ChatMessage]) -> Vec<usize> {
    messages
        .iter()
        .enumerate()
        .filter(|(_, message)| message.role == Role::User)
        .map(|(index, _)| index)
        .collect()
}

fn system(text: String) -> ChatMessage {
    ChatMessage {
        role: Role::System,
        content: text,
        images: Vec::new(),
    }
}

fn with_summary(prompt: &str, summary: Option<&str>) -> String {
    match summary {
        Some(summary) => format!("{prompt}\n\n{SUMMARY_LEAD}\n\n{summary}"),
        None => prompt.to_owned(),
    }
}

fn whole(system_prompt: String, history: &[ChatMessage]) -> Vec<ChatMessage> {
    let mut messages = Vec::with_capacity(history.len() + 1);
    messages.push(system(system_prompt));
    messages.extend_from_slice(history);
    messages
}

fn dropped_to_fit(system_prompt: String, history: &[ChatMessage], limit: u32) -> Vec<ChatMessage> {
    let room = limit.saturating_sub(tokens(&system_prompt));
    let starts = openings(history);
    let from = starts
        .iter()
        .copied()
        .find(|&start| size(&history[start..]) <= room)
        .or_else(|| starts.last().copied())
        .unwrap_or(0);
    whole(system_prompt, &history[from..])
}

pub(crate) fn plan(
    prompt: &str,
    history: &[ChatMessage],
    stored: Option<&Summary>,
    limit: u32,
    can_store: bool,
) -> Step {
    let starts = openings(history);
    let stored = stored.filter(|summary| {
        usize::try_from(summary.turns).is_ok_and(|turns| turns > 0 && turns < starts.len())
    });
    let (done, previous, rest) = match stored {
        Some(summary) => {
            let from = usize::try_from(summary.turns)
                .ok()
                .and_then(|turns| starts.get(turns).copied())
                .unwrap_or(0);
            (summary.turns, Some(summary.text.as_str()), &history[from..])
        }
        None => (0, None, history),
    };
    let current = with_summary(prompt, previous);
    if tokens(&current).saturating_add(size(rest)) <= limit {
        return Step::Ready(whole(current, rest));
    }
    let starts = openings(rest);
    let recent = limit / RECENT_SHARE;
    let split = starts
        .iter()
        .copied()
        .find(|&start| size(&rest[start..]) <= recent)
        .or_else(|| starts.last().copied())
        .unwrap_or(0);
    let fallback = dropped_to_fit(current, rest, limit);
    if split == 0 || !can_store {
        tracing::info!(
            limit,
            "a chat over the compaction limit was cut to its latest turns without a summary"
        );
        return Step::Ready(fallback);
    }
    let covered = rest[..split].to_vec();
    let added = u32::try_from(openings(&covered).len()).unwrap_or(u32::MAX);
    Step::Summarize(Compaction {
        turns: done.saturating_add(added),
        previous: previous.map(str::to_owned),
        covered,
        system: prompt.to_owned(),
        kept: rest[split..].to_vec(),
        fallback,
    })
}

impl Compaction {
    pub(crate) fn request(&self) -> Vec<ChatMessage> {
        let mut transcript = String::new();
        if let Some(previous) = &self.previous {
            let _ = write!(transcript, "Earlier summary:\n\n{previous}\n\n");
        }
        transcript.push_str("Conversation to add to the summary:\n\n");
        for message in &self.covered {
            let speaker = match message.role {
                Role::User => "Person",
                Role::Assistant => "Assistant",
                Role::System => "Instructions",
            };
            let _ = write!(transcript, "{speaker}:\n{}\n\n", message.content);
        }
        transcript.push_str("Write the summary now.");
        vec![
            system(SUMMARIZER.to_owned()),
            ChatMessage {
                role: Role::User,
                content: transcript,
                images: Vec::new(),
            },
        ]
    }

    fn summarized(self, text: &str) -> (Vec<ChatMessage>, Summary) {
        let messages = whole(with_summary(&self.system, Some(text)), &self.kept);
        (
            messages,
            Summary {
                turns: self.turns,
                text: text.to_owned(),
            },
        )
    }
}

pub(crate) async fn compacted<F, Fut>(
    step: Step,
    summarize: F,
) -> (Vec<ChatMessage>, Option<Summary>)
where
    F: FnOnce(Vec<ChatMessage>) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    let compaction = match step {
        Step::Ready(messages) => return (messages, None),
        Step::Summarize(compaction) => compaction,
    };
    match summarize(compaction.request()).await {
        Ok(text) if !text.trim().is_empty() => {
            let (messages, summary) = compaction.summarized(text.trim());
            (messages, Some(summary))
        }
        Ok(_) => {
            tracing::warn!(
                "the chat summary came back empty; the oldest turns were left out instead"
            );
            (compaction.fallback, None)
        }
        Err(reason) => {
            tracing::warn!(%reason, "the chat could not be summarized; the oldest turns were left out instead");
            (compaction.fallback, None)
        }
    }
}

#[cfg(test)]
mod tests;
