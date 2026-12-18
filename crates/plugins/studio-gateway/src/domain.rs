use std::fmt;
use std::num::NonZeroU32;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use studio_plugin::UserId;
use studio_ports::inference::{ChatMessage, Role, Tier};
use time::OffsetDateTime;
use uuid::Uuid;

const MAX_LAB_ID_LENGTH: usize = 63;
const MAX_IN_FLIGHT: u32 = 1024;
const MAX_PER_USER_IN_FLIGHT: u32 = 16;
const MAX_WAITING: u32 = 16_384;
const MAX_PER_USER_WAITING: u32 = 256;
const MAX_QUEUE_BUDGET_SECONDS: u32 = 1800;
const MAX_PROMPT_TOKENS: u32 = 131_072;
const MAX_COMPLETION_TOKENS: u32 = 70_000;
const CHARACTERS_PER_TOKEN: u32 = 4;
pub const TOKENS_PER_IMAGE: u32 = 2_048;
const PROMPT_MARGIN_DIVISOR: u32 = 4;
const TOKENS_PER_MESSAGE: u32 = 8;
pub const LEAST_ANSWER_TOKENS: u32 = 256;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "gateway_priority", rename_all = "snake_case")]
pub enum Priority {
    LiveClass,
    GradedWork,
    Tutor,
    Playground,
}

impl Priority {
    pub const HIGHEST_FIRST: [Self; 4] = [
        Self::LiveClass,
        Self::GradedWork,
        Self::Tutor,
        Self::Playground,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LiveClass => "live class",
            Self::GradedWork => "graded work",
            Self::Tutor => "tutor",
            Self::Playground => "playground",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerClass<T> {
    pub live_class: T,
    pub graded_work: T,
    pub tutor: T,
    pub playground: T,
}

impl<T> PerClass<T> {
    pub fn get(&self, priority: Priority) -> &T {
        match priority {
            Priority::LiveClass => &self.live_class,
            Priority::GradedWork => &self.graded_work,
            Priority::Tutor => &self.tutor,
            Priority::Playground => &self.playground,
        }
    }

    pub fn get_mut(&mut self, priority: Priority) -> &mut T {
        match priority {
            Priority::LiveClass => &mut self.live_class,
            Priority::GradedWork => &mut self.graded_work,
            Priority::Tutor => &mut self.tutor,
            Priority::Playground => &mut self.playground,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caps {
    pub prompt_tokens: NonZeroU32,
    pub completion_tokens: NonZeroU32,
}

impl Caps {
    pub fn check(self, place: &str) -> Result<Self, InvalidSettings> {
        if self.prompt_tokens.get() > MAX_PROMPT_TOKENS {
            return Err(InvalidSettings(format!(
                "{place}: the prompt cap is {}; the most the model accepts is {MAX_PROMPT_TOKENS} tokens.",
                self.prompt_tokens
            )));
        }
        if self.completion_tokens.get() > MAX_COMPLETION_TOKENS {
            return Err(InvalidSettings(format!(
                "{place}: the answer cap is {}; the most the gateway allows is {MAX_COMPLETION_TOKENS} tokens.",
                self.completion_tokens
            )));
        }
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub max_in_flight: NonZeroU32,
    pub per_user_in_flight: NonZeroU32,
    pub max_waiting: NonZeroU32,
    pub per_user_waiting: NonZeroU32,
    pub queue_budget_seconds: NonZeroU32,
    pub slots: PerClass<NonZeroU32>,
    pub lab_caps: Caps,
    pub playground_caps: Caps,
}

impl Settings {
    pub fn check(self) -> Result<Self, InvalidSettings> {
        if self.max_in_flight.get() > MAX_IN_FLIGHT {
            return Err(InvalidSettings(format!(
                "At most {MAX_IN_FLIGHT} requests can be in flight at once; {} was asked for.",
                self.max_in_flight
            )));
        }
        if self.per_user_in_flight.get() > MAX_PER_USER_IN_FLIGHT {
            return Err(InvalidSettings(format!(
                "A person may have at most {MAX_PER_USER_IN_FLIGHT} requests in flight; {} was asked for.",
                self.per_user_in_flight
            )));
        }
        if self.max_waiting.get() > MAX_WAITING {
            return Err(InvalidSettings(format!(
                "At most {MAX_WAITING} requests can wait in the queue; {} was asked for.",
                self.max_waiting
            )));
        }
        if self.per_user_waiting.get() > MAX_PER_USER_WAITING {
            return Err(InvalidSettings(format!(
                "A person may have at most {MAX_PER_USER_WAITING} requests waiting; {} was asked for.",
                self.per_user_waiting
            )));
        }
        if self.per_user_waiting > self.max_waiting {
            return Err(InvalidSettings(format!(
                "A person may have {} requests waiting, more than the {} the whole queue holds.",
                self.per_user_waiting, self.max_waiting
            )));
        }
        if self.queue_budget_seconds.get() > MAX_QUEUE_BUDGET_SECONDS {
            return Err(InvalidSettings(format!(
                "The queue budget can be at most {MAX_QUEUE_BUDGET_SECONDS} seconds; {} was asked for.",
                self.queue_budget_seconds
            )));
        }
        for priority in Priority::HIGHEST_FIRST {
            let slots = *self.slots.get(priority);
            if slots > self.max_in_flight {
                return Err(InvalidSettings(format!(
                    "The {} class is given {slots} slots, more than the {} requests allowed in flight in total.",
                    priority.label(),
                    self.max_in_flight
                )));
            }
        }
        self.lab_caps.check("Lab default")?;
        self.playground_caps.check("Playground")?;
        Ok(self)
    }

    pub fn queue_budget(self) -> Duration {
        Duration::from_secs(u64::from(self.queue_budget_seconds.get()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct InvalidSettings(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct LabId(String);

impl LabId {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidLabId> {
        let value = value.into();
        let mut chars = value.chars();
        let well_formed = chars
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && value.len() <= MAX_LAB_ID_LENGTH;
        if well_formed {
            Ok(Self(value))
        } else {
            Err(InvalidLabId(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LabId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "{0:?} is not a lab id: use 1 to 63 lowercase letters, digits and hyphens, starting with a letter or digit"
)]
pub struct InvalidLabId(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "gateway_request_kind", rename_all = "snake_case")]
pub enum RequestKind {
    Chat,
    Embedding,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "gateway_usage_source", rename_all = "snake_case")]
pub enum Source {
    Chat,
    Playground,
    Lab,
    ApiKey,
    Embeddings,
}

impl Source {
    pub const ALL: [Self; 5] = [
        Self::Chat,
        Self::Playground,
        Self::Lab,
        Self::ApiKey,
        Self::Embeddings,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Playground => "playground",
            Self::Lab => "lab",
            Self::ApiKey => "api_key",
            Self::Embeddings => "embeddings",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::Playground => "Playground",
            Self::Lab => "Lab notebooks",
            Self::ApiKey => "Access keys",
            Self::Embeddings => "Embeddings",
        }
    }
}

pub fn tier_name(tier: Tier) -> &'static str {
    match tier {
        Tier::Student => "student",
        Tier::Researcher => "researcher",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "gateway_outcome", rename_all = "snake_case")]
pub enum Outcome {
    Completed,
    CutShort,
    Failed,
    Cancelled,
    Refused,
}

impl Outcome {
    pub fn billable(self, completion_tokens: u32) -> bool {
        match self {
            Self::Completed | Self::CutShort | Self::Cancelled => true,
            Self::Failed => completion_tokens > 0,
            Self::Refused => false,
        }
    }
}

pub struct NewUsage {
    pub id: Uuid,
    pub user: UserId,
    pub lab: Option<LabId>,
    pub priority: Option<Priority>,
    pub source: Source,
    pub tier: Option<Tier>,
    pub access_key: Option<Uuid>,
    pub day: time::Date,
    pub month: time::Date,
    pub reserved_day: (i64, i64),
    pub reserved_month: (i64, i64),
    pub model: String,
    pub kind: RequestKind,
    pub outcome: Outcome,
    pub requested_completion_tokens: Option<NonZeroU32>,
    pub granted_completion_tokens: Option<NonZeroU32>,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub queue_wait_ms: u32,
    pub first_token_ms: Option<u32>,
    pub duration_ms: u32,
    pub at: OffsetDateTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ClassUsage {
    pub priority: Priority,
    pub requests: i64,
    pub refused: i64,
    pub cut_short: i64,
    pub clamped: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub p95_queue_wait_ms: i32,
    pub p95_first_token_ms: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ChatUsage {
    pub requests: i64,
    pub refused: i64,
    pub cut_short: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LabCaps {
    pub lab_id: LabId,
    pub priority: Priority,
    pub caps: Caps,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PersonalCaps {
    pub user_id: UserId,
    pub caps: Caps,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LabToken {
    pub id: Uuid,
    pub lab_id: LabId,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

const MAX_ACCESS_KEY_NAME_LENGTH: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyName(String);

impl KeyName {
    pub fn new(value: &str) -> Result<Self, InvalidKeyName> {
        let name = value.trim();
        if name.is_empty() || name.chars().count() > MAX_ACCESS_KEY_NAME_LENGTH {
            Err(InvalidKeyName)
        } else {
            Ok(Self(name.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, thiserror::Error)]
#[error(
    "Give the access key a name of up to {MAX_ACCESS_KEY_NAME_LENGTH} letters, for example \"My laptop\"."
)]
pub struct InvalidKeyName;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AccessKey {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub lab: Option<LabId>,
    pub priority: Priority,
    pub caps: Caps,
    pub personal: bool,
}

pub fn granted_completion_tokens(requested: Option<NonZeroU32>, cap: NonZeroU32) -> NonZeroU32 {
    requested.map_or(cap, |requested| requested.min(cap))
}

pub fn estimated_tokens(text: &str) -> u32 {
    tokens_of_characters(u32::try_from(text.chars().count()).unwrap_or(u32::MAX))
}

pub fn tokens_of_characters(characters: u32) -> u32 {
    characters.div_ceil(CHARACTERS_PER_TOKEN)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the conversation is about {estimated} tokens, over the cap of {cap}")]
pub struct PromptOverCap {
    pub estimated: u32,
    pub cap: NonZeroU32,
}

pub trait Turn {
    fn estimated(&self) -> u32;

    fn always_kept(&self) -> bool;

    fn opens_an_exchange(&self) -> bool;
}

impl Turn for ChatMessage {
    fn estimated(&self) -> u32 {
        let images = u32::try_from(self.images.len()).unwrap_or(u32::MAX);
        estimated_tokens(&self.content).saturating_add(images.saturating_mul(TOKENS_PER_IMAGE))
    }

    fn always_kept(&self) -> bool {
        self.role == Role::System
    }

    fn opens_an_exchange(&self) -> bool {
        self.role == Role::User
    }
}

fn leave_out_oldest_exchange<T: Turn>(messages: &mut Vec<T>) -> Option<u32> {
    let kept_from = messages.iter().rposition(Turn::opens_an_exchange)?;
    let oldest = messages
        .iter()
        .take(kept_from)
        .position(|message| !message.always_kept())?;
    let next = messages
        .iter()
        .enumerate()
        .take(kept_from)
        .skip(oldest.saturating_add(1))
        .find(|(_, message)| message.opens_an_exchange())
        .map_or(kept_from, |(index, _)| index);
    let mut index = 0_usize;
    let mut left_out = 0_u32;
    messages.retain(|message| {
        let leaves = (oldest..next).contains(&index) && !message.always_kept();
        index = index.saturating_add(1);
        if leaves {
            left_out = left_out.saturating_add(message.estimated());
        }
        !leaves
    });
    Some(left_out)
}

fn fit_conversation_beside<T: Turn>(
    mut messages: Vec<T>,
    beside: u32,
    cap: NonZeroU32,
) -> Result<Vec<T>, PromptOverCap> {
    let mut estimated = conversation_tokens(&messages).saturating_add(beside);
    while estimated > cap.get() {
        let left_out =
            leave_out_oldest_exchange(&mut messages).ok_or(PromptOverCap { estimated, cap })?;
        estimated = estimated.saturating_sub(left_out);
    }
    Ok(messages)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "the conversation is about {estimated} tokens, which leaves no room for an answer in the {context} tokens the model reads at once"
)]
pub struct PromptOverContext {
    pub estimated: u32,
    pub context: NonZeroU32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PromptRefused {
    #[error(transparent)]
    OverCap(#[from] PromptOverCap),
    #[error(transparent)]
    OverContext(#[from] PromptOverContext),
}

pub fn prompt_allowance(estimated: u32, messages: usize) -> u32 {
    let per_message = u32::try_from(messages)
        .unwrap_or(u32::MAX)
        .saturating_mul(TOKENS_PER_MESSAGE);
    estimated
        .saturating_add(estimated.div_ceil(PROMPT_MARGIN_DIVISOR))
        .saturating_add(per_message)
}

pub fn answer_room(context: NonZeroU32, estimated: u32, messages: usize) -> u32 {
    context
        .get()
        .saturating_sub(prompt_allowance(estimated, messages))
}

pub fn fit_answer(
    granted: NonZeroU32,
    context: Option<NonZeroU32>,
    estimated: u32,
    messages: usize,
) -> Result<NonZeroU32, PromptOverContext> {
    let Some(context) = context else {
        return Ok(granted);
    };
    let room = answer_room(context, estimated, messages);
    let least = granted.get().min(LEAST_ANSWER_TOKENS);
    match NonZeroU32::new(room) {
        Some(room) if room.get() >= least => Ok(granted.min(room)),
        _ => Err(PromptOverContext { estimated, context }),
    }
}

pub fn fit_window<T: Turn>(
    messages: Vec<T>,
    cap: NonZeroU32,
    context: Option<NonZeroU32>,
    granted: NonZeroU32,
) -> Result<(Vec<T>, NonZeroU32), PromptRefused> {
    fit_window_beside(messages, 0, cap, context, granted)
}

pub fn fit_window_beside<T: Turn>(
    messages: Vec<T>,
    beside: u32,
    cap: NonZeroU32,
    context: Option<NonZeroU32>,
    granted: NonZeroU32,
) -> Result<(Vec<T>, NonZeroU32), PromptRefused> {
    let mut messages = fit_conversation_beside(messages, beside, cap)?;
    let mut estimated = conversation_tokens(&messages).saturating_add(beside);
    loop {
        match fit_answer(granted, context, estimated, messages.len()) {
            Ok(answer) => return Ok((messages, answer)),
            Err(over) => {
                let left_out = leave_out_oldest_exchange(&mut messages).ok_or(over)?;
                estimated = estimated.saturating_sub(left_out);
            }
        }
    }
}

pub fn conversation_tokens<T: Turn>(messages: &[T]) -> u32 {
    messages
        .iter()
        .map(Turn::estimated)
        .fold(0, u32::saturating_add)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModelContext {
    pub model: String,
    pub tokens: NonZeroU32,
}

pub fn caps_warning(name: &str, caps: Caps, context: &ModelContext) -> Option<String> {
    let together = caps
        .prompt_tokens
        .get()
        .saturating_add(caps.completion_tokens.get());
    if together <= context.tokens.get() {
        return None;
    }
    let room = answer_room(context.tokens, caps.prompt_tokens.get(), 1);
    let outcome = if room < LEAST_ANSWER_TOKENS {
        "A request whose prompt fills the prompt cap leaves no room for an answer: the gateway first leaves out earlier turns, and refuses the request as too long if that is not enough.".to_owned()
    } else {
        format!(
            "Answers are shortened to fit: a request whose prompt fills the prompt cap gets an answer of at most about {room} tokens, and the full answer cap only when the prompt is short."
        )
    };
    Some(format!(
        "The {name} prompt cap ({}) and answer cap ({}) add up to {together} tokens, more than the {} tokens {} reads at once. {outcome}",
        caps.prompt_tokens, caps.completion_tokens, context.tokens, context.model
    ))
}

pub fn estimated_wait(position: usize, usable_slots: u32, mean_service: Duration) -> Duration {
    let slots = usize::try_from(usable_slots.max(1)).unwrap_or(usize::MAX);
    let rounds = u32::try_from(position.div_ceil(slots)).unwrap_or(u32::MAX);
    mean_service.saturating_mul(rounds)
}

pub fn next_mean_service(mean: Duration, latest: Duration) -> Duration {
    mean.saturating_mul(3).saturating_add(latest) / 4
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModelOff {
    pub model: String,
    #[serde(with = "time::serde::rfc3339")]
    pub turned_off_at: OffsetDateTime,
}

pub const MAX_EMBEDDING_INPUTS: usize = 256;
pub const MAX_EMBEDDING_INPUT_TOKENS: u32 = 8_192;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EmbeddingInputRefused {
    #[error("There is nothing to embed. Send input as a piece of text or a list of texts.")]
    Empty,
    #[error(
        "You sent {0} texts in one request; the gateway embeds at most {MAX_EMBEDDING_INPUTS} at a time. Split them into batches of {MAX_EMBEDDING_INPUTS} or fewer."
    )]
    TooMany(usize),
    #[error("Text number {0} is empty. Remove it, or put some text in it.")]
    Blank(usize),
    #[error(
        "Text number {number} is about {estimated} tokens; each text can be at most {MAX_EMBEDDING_INPUT_TOKENS} tokens. Split long passages into smaller chunks."
    )]
    TooLong { number: usize, estimated: u32 },
}

pub fn embedding_input_tokens(inputs: &[String]) -> Result<u32, EmbeddingInputRefused> {
    if inputs.is_empty() {
        return Err(EmbeddingInputRefused::Empty);
    }
    if inputs.len() > MAX_EMBEDDING_INPUTS {
        return Err(EmbeddingInputRefused::TooMany(inputs.len()));
    }
    let mut total: u32 = 0;
    for (index, input) in inputs.iter().enumerate() {
        let number = index.saturating_add(1);
        if input.trim().is_empty() {
            return Err(EmbeddingInputRefused::Blank(number));
        }
        let estimated = estimated_tokens(input);
        if estimated > MAX_EMBEDDING_INPUT_TOKENS {
            return Err(EmbeddingInputRefused::TooLong { number, estimated });
        }
        total = total.saturating_add(estimated);
    }
    Ok(total)
}

#[cfg(test)]
mod context_tests {
    use std::num::NonZeroU32;

    use studio_ports::inference::{ChatMessage, Role};

    use super::{
        Caps, ModelContext, PromptOverCap, PromptOverContext, PromptRefused, answer_room,
        caps_warning, fit_answer, fit_window,
    };

    const CONTEXT: NonZeroU32 = NonZeroU32::MIN.saturating_add(131_071);
    const CAP: NonZeroU32 = NonZeroU32::MIN.saturating_add(69_999);

    fn tokens(value: u32) -> NonZeroU32 {
        NonZeroU32::new(value).unwrap_or(NonZeroU32::MIN)
    }

    fn message(role: Role, estimated_tokens: usize) -> ChatMessage {
        ChatMessage {
            role,
            content: "x".repeat(estimated_tokens * 4),
            images: Vec::new(),
        }
    }

    fn context() -> ModelContext {
        ModelContext {
            model: "served-chat".to_owned(),
            tokens: CONTEXT,
        }
    }

    #[test]
    fn a_short_prompt_keeps_the_whole_answer_cap_of_seventy_thousand() {
        assert_eq!(fit_answer(CAP, Some(CONTEXT), 20, 1), Ok(CAP));
    }

    #[test]
    fn a_prompt_of_seventy_thousand_tokens_shortens_the_answer_to_what_fits() {
        let granted = fit_answer(CAP, Some(CONTEXT), 70_000, 1);

        assert_eq!(granted, Ok(tokens(131_072 - 70_000 - 17_500 - 8)));
        assert!(granted.is_ok_and(|granted| 70_000 + granted.get() < CONTEXT.get()));
    }

    #[test]
    fn a_prompt_near_the_context_gets_the_little_room_that_is_left() {
        let granted = fit_answer(CAP, Some(CONTEXT), 104_000, 1);

        assert_eq!(granted, Ok(tokens(131_072 - 104_000 - 26_000 - 8)));
    }

    #[test]
    fn a_prompt_that_leaves_too_little_room_is_refused_as_too_long() {
        assert_eq!(
            fit_answer(CAP, Some(CONTEXT), 104_800, 1),
            Err(PromptOverContext {
                estimated: 104_800,
                context: CONTEXT,
            })
        );
    }

    #[test]
    fn a_small_answer_asked_for_still_fits_in_little_room() {
        assert_eq!(answer_room(CONTEXT, 104_800, 1), 64);
        assert_eq!(
            fit_answer(tokens(50), Some(CONTEXT), 104_800, 1),
            Ok(tokens(50))
        );
    }

    #[test]
    fn an_unknown_context_leaves_the_answer_cap_alone() {
        assert_eq!(fit_answer(CAP, None, 200_000, 1), Ok(CAP));
    }

    #[test]
    fn earlier_turns_are_left_out_before_a_prompt_is_refused_for_the_context() {
        let messages = vec![
            message(Role::System, 10),
            message(Role::User, 70_000),
            message(Role::Assistant, 40_000),
            message(Role::User, 1_000),
        ];

        let fitted = fit_window(messages, CONTEXT, Some(CONTEXT), CAP);

        let roles = fitted
            .as_ref()
            .map(|(kept, _)| kept.iter().map(|message| message.role).collect::<Vec<_>>());
        assert_eq!(roles, Ok(vec![Role::System, Role::User]));
        assert_eq!(fitted.map(|(_, granted)| granted), Ok(CAP));
    }

    fn sizes(fitted: &Result<(Vec<ChatMessage>, NonZeroU32), PromptRefused>) -> Vec<(Role, usize)> {
        fitted
            .as_ref()
            .map(|(kept, _)| {
                kept.iter()
                    .map(|message| (message.role, message.content.len() / 4))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn a_question_leaves_together_with_its_answer_so_the_history_never_opens_with_an_answer() {
        let messages = vec![
            message(Role::System, 10),
            message(Role::User, 100),
            message(Role::Assistant, 300),
            message(Role::User, 200),
            message(Role::Assistant, 300),
            message(Role::User, 50),
        ];

        let fitted = fit_window(messages, tokens(600), None, CAP);

        assert_eq!(
            sizes(&fitted),
            [
                (Role::System, 10),
                (Role::User, 200),
                (Role::Assistant, 300),
                (Role::User, 50)
            ]
        );
    }

    #[test]
    fn system_messages_stay_wherever_they_are_and_an_opening_answer_leaves_alone() {
        let messages = vec![
            message(Role::Assistant, 300),
            message(Role::System, 10),
            message(Role::User, 100),
            message(Role::System, 20),
            message(Role::Assistant, 300),
            message(Role::User, 50),
            message(Role::Assistant, 40),
        ];

        let without_the_greeting = fit_window(messages.clone(), tokens(600), None, CAP);
        let latest_only = fit_window(messages, tokens(200), None, CAP);

        assert_eq!(
            sizes(&without_the_greeting),
            [
                (Role::System, 10),
                (Role::User, 100),
                (Role::System, 20),
                (Role::Assistant, 300),
                (Role::User, 50),
                (Role::Assistant, 40)
            ]
        );
        assert_eq!(
            sizes(&latest_only),
            [
                (Role::System, 10),
                (Role::System, 20),
                (Role::User, 50),
                (Role::Assistant, 40)
            ]
        );
    }

    #[test]
    fn the_latest_question_and_everything_after_it_is_never_left_out() {
        let messages = vec![
            message(Role::System, 10),
            message(Role::User, 100),
            message(Role::Assistant, 100),
            message(Role::User, 400),
            message(Role::Assistant, 300),
        ];

        let refused = fit_window(messages, tokens(600), None, CAP);

        assert_eq!(
            refused,
            Err(PromptRefused::OverCap(PromptOverCap {
                estimated: 710,
                cap: tokens(600)
            }))
        );
    }

    #[test]
    fn a_conversation_without_a_question_is_not_cut() {
        let messages = vec![
            message(Role::System, 10),
            message(Role::Assistant, 400),
            message(Role::Assistant, 300),
        ];

        let refused = fit_window(messages, tokens(600), None, CAP);

        assert!(matches!(refused, Err(PromptRefused::OverCap(_))));
    }

    #[test]
    fn a_single_message_too_long_for_the_context_is_refused() {
        let refused = fit_window(
            vec![message(Role::User, 105_000)],
            CONTEXT,
            Some(CONTEXT),
            CAP,
        );

        assert!(matches!(refused, Err(PromptRefused::OverContext(_))));
    }

    #[test]
    fn caps_that_fit_the_context_bring_no_warning() {
        let caps = Caps {
            prompt_tokens: tokens(32_768),
            completion_tokens: tokens(8_192),
        };

        assert_eq!(caps_warning("lab", caps, &context()), None);
    }

    #[test]
    fn caps_of_seventy_thousand_each_warn_that_answers_are_shortened() {
        let caps = Caps {
            prompt_tokens: CAP,
            completion_tokens: CAP,
        };

        let warning = caps_warning("lab", caps, &context()).unwrap_or_default();

        assert!(
            warning.contains(
                "add up to 140000 tokens, more than the 131072 tokens served-chat reads at once"
            ),
            "{warning}"
        );
        assert!(warning.contains("at most about 43564 tokens"), "{warning}");
    }

    #[test]
    fn a_prompt_cap_as_large_as_the_context_warns_that_long_prompts_are_refused() {
        let caps = Caps {
            prompt_tokens: CONTEXT,
            completion_tokens: CAP,
        };

        let warning = caps_warning("playground", caps, &context()).unwrap_or_default();

        assert!(
            warning.starts_with("The playground prompt cap (131072)"),
            "{warning}"
        );
        assert!(
            warning.contains("refuses the request as too long"),
            "{warning}"
        );
    }
}
