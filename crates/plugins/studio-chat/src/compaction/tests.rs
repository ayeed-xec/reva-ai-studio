use std::cell::Cell;
use std::num::NonZeroU32;

use studio_ports::inference::{ChatMessage, Role};

use super::{SUMMARY_TOKENS, Step, Summary, compacted, limit, plan, tokens};

const PROMPT: &str = "You are the class tutor.";
const LIMIT: u32 = 20_000;

fn message(role: Role, content: String) -> ChatMessage {
    ChatMessage {
        role,
        content,
        images: Vec::new(),
    }
}

fn turns(count: usize, characters: usize) -> Vec<ChatMessage> {
    (0..count)
        .flat_map(|turn| {
            [
                message(
                    Role::User,
                    format!("question {turn} {}", "q".repeat(characters)),
                ),
                message(
                    Role::Assistant,
                    format!("answer {turn} {}", "a".repeat(characters)),
                ),
            ]
        })
        .chain([message(Role::User, "the latest question".to_owned())])
        .collect()
}

fn sent(step: &Step) -> Option<&[ChatMessage]> {
    match step {
        Step::Ready(messages) => Some(messages),
        Step::Summarize(_) => None,
    }
}

fn size(messages: &[ChatMessage]) -> u32 {
    messages
        .iter()
        .map(|message| tokens(&message.content))
        .sum()
}

#[test]
fn a_chat_under_the_limit_is_sent_whole() {
    let history = turns(4, 400);

    let step = plan(PROMPT, &history, None, LIMIT, true);

    let messages = sent(&step).unwrap_or_default();
    assert_eq!(messages.len(), history.len() + 1);
    assert_eq!(messages[0].role, Role::System);
    assert_eq!(messages[0].content, PROMPT);
    assert_eq!(&messages[1..], history.as_slice());
}

#[test]
fn passing_the_limit_summarizes_the_older_turns_and_keeps_the_latest_word_for_word()
-> Result<(), String> {
    let history = turns(20, 4_000);
    assert!(size(&history) > LIMIT);

    let Step::Summarize(compaction) = plan(PROMPT, &history, None, LIMIT, true) else {
        return Err("a chat over the limit was not summarized".to_owned());
    };

    let asked = compaction.request();
    assert_eq!(asked[0].role, Role::System);
    assert!(asked[1].content.contains("question 0 "));
    assert!(asked[1].content.contains("answer 18 "));
    assert!(!asked[1].content.contains("the latest question"));
    assert_eq!(compaction.turns, 19);
    assert_eq!(compaction.kept, history[38..].to_vec());
    Ok(())
}

#[tokio::test]
async fn a_summary_replaces_the_older_turns_and_the_recent_ones_stay_verbatim() {
    let history = turns(20, 4_000);
    let step = plan(PROMPT, &history, None, LIMIT, true);

    let (messages, summary) = compacted(step, |_| async {
        Ok::<_, String>("  Facts: the person trains a CNN in train.py.  ".to_owned())
    })
    .await;

    assert_eq!(
        summary,
        Some(Summary {
            turns: 19,
            text: "Facts: the person trains a CNN in train.py.".to_owned(),
        })
    );
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[0].role, Role::System);
    assert!(messages[0].content.starts_with(PROMPT));
    assert!(
        messages[0]
            .content
            .ends_with("Facts: the person trains a CNN in train.py.")
    );
    assert_eq!(&messages[1..], &history[38..]);
    assert!(size(&messages) < LIMIT / 4);
}

#[tokio::test]
async fn below_the_limit_a_stored_summary_is_reused_and_nothing_is_summarized_again() {
    let mut history = turns(20, 4_000);
    history.pop();
    history.extend(turns(3, 400));
    let stored = Summary {
        turns: 20,
        text: "Facts: the person trains a CNN.".to_owned(),
    };
    let asked = Cell::new(false);

    let step = plan(PROMPT, &history, Some(&stored), LIMIT, true);
    let (messages, summary) = compacted(step, |_| {
        asked.set(true);
        async { Ok::<_, String>("unused".to_owned()) }
    })
    .await;

    assert!(!asked.get());
    assert_eq!(summary, None);
    assert!(
        messages[0]
            .content
            .ends_with("Facts: the person trains a CNN.")
    );
    assert_eq!(&messages[1..], &history[40..]);
}

#[test]
fn passing_the_limit_again_folds_the_stored_summary_into_the_new_one() -> Result<(), String> {
    let mut history = turns(20, 4_000);
    history.pop();
    history.extend(turns(20, 4_000));
    let stored = Summary {
        turns: 20,
        text: "Facts: the person trains a CNN.".to_owned(),
    };

    let Step::Summarize(compaction) = plan(PROMPT, &history, Some(&stored), LIMIT, true) else {
        return Err("the chat was not summarized again past the limit".to_owned());
    };

    let asked = compaction.request();
    assert!(asked[1].content.contains("Facts: the person trains a CNN."));
    assert!(!asked[1].content.contains("question 19 "));
    assert!(asked[1].content.contains("question 0 "));
    assert_eq!(compaction.turns, 39);
    Ok(())
}

#[tokio::test]
async fn when_summarizing_fails_the_oldest_turns_are_left_out_to_fit() {
    let history = turns(20, 4_000);
    for answer in [
        Err("the model is not reachable".to_owned()),
        Ok("   ".to_owned()),
    ] {
        let step = plan(PROMPT, &history, None, LIMIT, true);

        let (messages, summary) = compacted(step, |_| async { answer }).await;

        assert_eq!(summary, None);
        assert_eq!(messages[0].content, PROMPT);
        assert!(size(&messages) <= LIMIT);
        assert!(messages.len() > 3);
        assert_eq!(messages.last(), history.last());
        assert_eq!(messages[1].role, Role::User);
        let kept = messages.len() - 1;
        assert_eq!(&messages[1..], &history[history.len() - kept..]);
    }
}

#[test]
fn a_chat_that_cannot_keep_a_summary_is_cut_without_asking_for_one() {
    let history = turns(20, 4_000);

    let step = plan(PROMPT, &history, None, LIMIT, false);

    let messages = sent(&step).unwrap_or_default();
    assert!(!messages.is_empty());
    assert!(size(messages) <= LIMIT);
    assert_eq!(messages.last(), history.last());
}

#[test]
fn a_summary_that_no_longer_matches_the_chat_is_ignored() {
    let history = turns(2, 100);
    let stale = Summary {
        turns: 9,
        text: "From another chat.".to_owned(),
    };

    let step = plan(PROMPT, &history, Some(&stale), LIMIT, true);

    let messages = sent(&step).unwrap_or_default();
    assert_eq!(messages[0].content, PROMPT);
    assert_eq!(&messages[1..], history.as_slice());
}

#[test]
fn the_limit_stays_below_what_the_model_reads_at_once() {
    let answer = NonZeroU32::MIN.saturating_add(4095);
    let context = NonZeroU32::new(131_072);
    let small = NonZeroU32::new(32_768);

    assert_eq!(limit(65_536, None, answer), 65_536);
    assert_eq!(limit(65_536, context, answer), 65_536);
    assert_eq!(
        limit(1_000_000, context, answer),
        (131_072 - 4_096 - SUMMARY_TOKENS.get()) / 4 * 3
    );
    assert_eq!(limit(65_536, small, answer), (32_768 - 8_192) / 4 * 3);
}
