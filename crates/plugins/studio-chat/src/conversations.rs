use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::compaction::Summary;
use crate::store::{self, ConversationRow, SavedConversation};

const LIST_LENGTH: i64 = 50;
const MAX_TURNS: usize = 200;
const MAX_TITLE_CHARS: usize = 80;
const MAX_CHARS: usize = 400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TurnStatus {
    Complete,
    CutShort,
    Stopped,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedAttachment {
    id: Uuid,
    name: String,
    kind: String,
    notes: Vec<String>,
    images: u32,
    characters: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedTurn {
    model: String,
    question: String,
    answer: String,
    status: TurnStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failure: Option<String>,
    #[serde(default)]
    attachments: Vec<SavedAttachment>,
}

impl SavedTurn {
    fn chars(&self) -> usize {
        self.question.chars().count()
            + self.answer.chars().count()
            + self
                .failure
                .as_deref()
                .map_or(0, |failure| failure.chars().count())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConversationForm {
    model: String,
    turns: Vec<SavedTurn>,
}

#[derive(Serialize)]
pub(crate) struct ConversationList {
    conversations: Vec<ConversationSummary>,
}

#[derive(Serialize)]
struct ConversationSummary {
    id: Uuid,
    title: String,
    model: String,
    turns: i32,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct ConversationView {
    id: Uuid,
    title: String,
    model: String,
    turns: Vec<SavedTurn>,
    #[serde(skip_serializing_if = "Option::is_none")]
    compaction: Option<Summary>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

fn unavailable() -> Problem {
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "chat_unavailable",
        "Your earlier chats could not be read or saved right now. Try again in a minute.",
    )
}

fn not_found() -> Problem {
    Problem::new(
        StatusCode::NOT_FOUND,
        "conversation_not_found",
        "This chat does not exist, or it is not one of yours.",
    )
}

fn invalid(message: &str) -> Problem {
    Problem::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_conversation",
        message.to_owned(),
    )
}

fn title_of(question: &str) -> String {
    let words = question.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= MAX_TITLE_CHARS {
        return words;
    }
    let cut: String = words.chars().take(MAX_TITLE_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

fn checked(form: &ConversationForm) -> Result<String, Problem> {
    if form.model.trim().is_empty() {
        return Err(invalid("Say which model the chat used."));
    }
    let Some(first) = form.turns.first() else {
        return Err(invalid("A chat is saved once it has a question in it."));
    };
    if form.turns.len() > MAX_TURNS {
        return Err(invalid(
            "This chat has more than 200 questions. Start a new chat to carry on.",
        ));
    }
    if form.turns.iter().map(SavedTurn::chars).sum::<usize>() > MAX_CHARS {
        return Err(invalid(
            "This chat is too long to keep. Start a new chat to carry on.",
        ));
    }
    let title = title_of(&first.question);
    if title.is_empty() {
        return Err(invalid("The first question of a chat cannot be empty."));
    }
    Ok(title)
}

fn view(row: ConversationRow) -> Result<ConversationView, Problem> {
    let turns: Vec<SavedTurn> = serde_json::from_value(row.turns).map_err(|_| unavailable())?;
    let compaction = row
        .summary
        .zip(
            row.summary_turns
                .and_then(|turns| u32::try_from(turns).ok()),
        )
        .map(|(text, turns)| Summary { turns, text });
    Ok(ConversationView {
        id: row.id,
        title: row.title,
        model: row.model,
        turns,
        compaction,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<ConversationList>, Problem> {
    let rows = store::conversations(state.db.pool(), caller.user().as_uuid(), LIST_LENGTH)
        .await
        .map_err(|_| unavailable())?;
    Ok(Json(ConversationList {
        conversations: rows
            .into_iter()
            .map(|row| ConversationSummary {
                id: row.id,
                title: row.title,
                model: row.model,
                turns: row.turns,
                updated_at: row.updated_at,
            })
            .collect(),
    }))
}

pub(crate) async fn one(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<Json<ConversationView>, Problem> {
    let row = store::conversation(state.db.pool(), caller.user().as_uuid(), id)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(not_found)?;
    Ok(Json(view(row)?))
}

pub(crate) async fn start(
    State(state): State<PluginState>,
    caller: Caller,
    Json(form): Json<ConversationForm>,
) -> Result<(StatusCode, Json<ConversationView>), Problem> {
    let title = checked(&form)?;
    let turns = serde_json::to_value(&form.turns).map_err(|_| unavailable())?;
    let saved = SavedConversation {
        id: Uuid::now_v7(),
        owner: caller.user().as_uuid(),
        title: &title,
        model: &form.model,
        turns: &turns,
        at: state.clock.now(),
    };
    store::insert_conversation(state.db.pool(), &saved)
        .await
        .map_err(|_| unavailable())?;
    let (id, at) = (saved.id, saved.at);
    Ok((
        StatusCode::CREATED,
        Json(ConversationView {
            id,
            title,
            model: form.model,
            turns: form.turns,
            compaction: None,
            created_at: at,
            updated_at: at,
        }),
    ))
}

pub(crate) async fn save(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(form): Json<ConversationForm>,
) -> Result<Json<ConversationView>, Problem> {
    let title = checked(&form)?;
    let turns = serde_json::to_value(&form.turns).map_err(|_| unavailable())?;
    let owner = caller.user().as_uuid();
    let saved = SavedConversation {
        id,
        owner,
        title: &title,
        model: &form.model,
        turns: &turns,
        at: state.clock.now(),
    };
    if !store::update_conversation(state.db.pool(), &saved)
        .await
        .map_err(|_| unavailable())?
    {
        return Err(not_found());
    }
    let row = store::conversation(state.db.pool(), owner, id)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(not_found)?;
    Ok(Json(view(row)?))
}

pub(crate) async fn forget(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    if store::remove_conversation(state.db.pool(), caller.user().as_uuid(), id)
        .await
        .map_err(|_| unavailable())?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found())
    }
}

#[cfg(test)]
mod tests {
    use super::title_of;

    #[test]
    fn titles_a_chat_by_its_first_question() {
        assert_eq!(
            title_of("  What is\n overfitting?  "),
            "What is overfitting?"
        );
        let title = title_of(&"word ".repeat(40));
        assert_eq!(title.chars().count(), 80);
        assert_eq!(title.chars().last(), Some('…'));
    }
}
