use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_plugin::{Caller, Permission, PluginState, Problem, Scope};
use studio_ports::roster::{BatchId, PersonId, Roster};
use uuid::Uuid;

use crate::USE_RESEARCH_MODELS;

const CREATE_LABS: Permission = Permission::new("labs.create");
const TEACH_BATCH: Permission = Permission::new("people.import_roster");
const UNAVAILABLE: &str = "The tutor settings could not be read right now. Try again in a minute.";

pub(crate) type Batches = Arc<dyn Roster>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Strictness {
    Relaxed,
    #[default]
    Standard,
    Strict,
}

impl Strictness {
    fn key(self) -> &'static str {
        match self {
            Self::Relaxed => "relaxed",
            Self::Standard => "standard",
            Self::Strict => "strict",
        }
    }

    fn parse(key: &str) -> Option<Self> {
        [Self::Relaxed, Self::Standard, Self::Strict]
            .into_iter()
            .find(|strictness| strictness.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Teaching {
    Direct,
    Tutor(Strictness),
}

impl Teaching {
    pub(crate) fn prompt_name(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Tutor(Strictness::Relaxed) => "tutor_relaxed",
            Self::Tutor(Strictness::Standard) => "tutor_standard",
            Self::Tutor(Strictness::Strict) => "tutor_strict",
        }
    }
}

pub(crate) fn answers_directly(caller: &Caller) -> bool {
    caller.holds(CREATE_LABS) || caller.holds(USE_RESEARCH_MODELS)
}

pub(crate) fn strictest(settings: impl IntoIterator<Item = Strictness>) -> Strictness {
    settings.into_iter().max().unwrap_or_default()
}

pub(crate) async fn system_prompt(
    state: &PluginState,
    roster: &Batches,
    caller: &Caller,
) -> Result<String, Problem> {
    let teaching = if answers_directly(caller) {
        Teaching::Direct
    } else {
        let batches = roster
            .batches_of(PersonId::from_uuid(caller.user().as_uuid()))
            .await
            .map_err(|_| unavailable())?;
        let ids: Vec<Uuid> = batches.into_iter().map(BatchId::as_uuid).collect();
        Teaching::Tutor(strictest(saved(state.db.pool(), &ids).await?))
    };
    sqlx::query_scalar("SELECT body FROM chat_prompts WHERE name = $1")
        .bind(teaching.prompt_name())
        .fetch_one(state.db.pool())
        .await
        .map_err(|_| unavailable())
}

async fn saved(pool: &PgPool, batches: &[Uuid]) -> Result<Vec<Strictness>, Problem> {
    let keys: Vec<String> =
        sqlx::query_scalar("SELECT strictness FROM chat_batch_tutoring WHERE batch_id = ANY($1)")
            .bind(batches)
            .fetch_all(pool)
            .await
            .map_err(|_| unavailable())?;
    Ok(keys
        .iter()
        .filter_map(|key| Strictness::parse(key))
        .collect())
}

#[derive(Serialize)]
pub(crate) struct BatchTutoring {
    strictness: Strictness,
    can_set: bool,
}

#[derive(Deserialize)]
pub(crate) struct NewStrictness {
    strictness: Strictness,
}

pub(crate) async fn batch(
    State(state): State<PluginState>,
    caller: Caller,
    Path(batch): Path<Uuid>,
) -> Result<Json<BatchTutoring>, Problem> {
    let can_set = caller.holds_on(TEACH_BATCH, Scope::Batch(batch));
    let strictness = strictest(saved(state.db.pool(), &[batch]).await?);
    Ok(Json(BatchTutoring {
        strictness,
        can_set,
    }))
}

pub(crate) async fn set_batch(
    State(state): State<PluginState>,
    caller: Caller,
    Path(batch): Path<Uuid>,
    Json(change): Json<NewStrictness>,
) -> Result<Json<BatchTutoring>, Problem> {
    if !caller.holds_on(TEACH_BATCH, Scope::Batch(batch)) {
        return Err(Problem::new(
            StatusCode::FORBIDDEN,
            "not_teaching",
            "Only faculty who teach this batch can set how strict its tutor is.",
        ));
    }
    sqlx::query(
        "INSERT INTO chat_batch_tutoring (batch_id, strictness, set_by, set_at) \
         VALUES ($1, $2, $3, $4) ON CONFLICT (batch_id) DO UPDATE \
         SET strictness = EXCLUDED.strictness, set_by = EXCLUDED.set_by, set_at = EXCLUDED.set_at",
    )
    .bind(batch)
    .bind(change.strictness.key())
    .bind(caller.user().as_uuid())
    .bind(state.clock.now())
    .execute(state.db.pool())
    .await
    .map_err(|_| unavailable())?;
    Ok(Json(BatchTutoring {
        strictness: change.strictness,
        can_set: true,
    }))
}

fn unavailable() -> Problem {
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "tutor_unavailable",
        UNAVAILABLE,
    )
}

#[cfg(test)]
mod tests {
    use studio_plugin::{Caller, Permission, UserId};
    use uuid::Uuid;

    use super::{Strictness, Teaching, answers_directly, strictest};

    fn caller(permissions: &[&'static str]) -> Caller {
        Caller::new(
            UserId::from_uuid(Uuid::nil()),
            permissions.iter().map(|name| Permission::new(name)),
        )
    }

    #[test]
    fn students_get_a_tutor_and_staff_get_direct_answers() {
        assert!(!answers_directly(&caller(&["chat.use"])));
        assert!(answers_directly(&caller(&["chat.use", "labs.create"])));
        assert!(answers_directly(&caller(&[
            "chat.use",
            "gateway.use_research_models"
        ])));
    }

    #[test]
    fn each_teaching_mode_has_its_own_prompt() {
        assert_eq!(Teaching::Direct.prompt_name(), "direct");
        assert_eq!(
            Teaching::Tutor(Strictness::Relaxed).prompt_name(),
            "tutor_relaxed"
        );
        assert_eq!(
            Teaching::Tutor(Strictness::Standard).prompt_name(),
            "tutor_standard"
        );
        assert_eq!(
            Teaching::Tutor(Strictness::Strict).prompt_name(),
            "tutor_strict"
        );
    }

    #[test]
    fn the_strictest_batch_setting_wins_and_none_means_standard() {
        assert_eq!(strictest([]), Strictness::Standard);
        assert_eq!(
            strictest([Strictness::Relaxed, Strictness::Strict]),
            Strictness::Strict
        );
        assert_eq!(strictest([Strictness::Relaxed]), Strictness::Relaxed);
    }
}
