use std::fmt::Write as _;
use std::num::NonZeroU32;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use studio_plugin::{Caller, Permission, PluginState, Problem, Scope};
use studio_ports::experiments::{AiHelpLevel as AiHelp, Experiments, NotebookAiDefaults};
use studio_ports::inference::{ChatMessage, ChatRequest, Role, StreamEvent, Thinking};
use studio_ports::metering::MeteredChat;
use studio_ports::roster::{BatchId, PersonId};
use uuid::Uuid;

use crate::http::{Inference, Meter, chosen_model, not_metered, refused};
use crate::store::{self, StoredAnswer};
use crate::teaching::Batches;

pub(crate) type Briefs = Arc<dyn Experiments>;

const CREATE_LABS: Permission = Permission::new("labs.create");
const TEACH_BATCH: Permission = Permission::new("people.import_roster");
const MAX_CODE_CHARS: usize = 20_000;
const MAX_ERROR_CHARS: usize = 4_000;
const MAX_QUESTION_CHARS: usize = 500;
const MAX_ANSWER_CHARS: usize = 4_000;
const MAX_QUESTIONS: usize = 3;
const MAX_STORED_ANSWERS: i64 = 30;
const MAX_TOKENS: NonZeroU32 = NonZeroU32::MIN.saturating_add(2047);
const CODE_LEFT_OUT: &str = "(code left out: this experiment allows hints and explanations only)";
const UNAVAILABLE: &str =
    "The notebook AI could not read the experiment right now. Try again in a minute.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Action {
    Explain,
    Hint,
    WriteCode,
    Check,
    FixError,
}

const ALL_ACTIONS: [Action; 5] = [
    Action::Explain,
    Action::Hint,
    Action::WriteCode,
    Action::Check,
    Action::FixError,
];

impl Action {
    fn task(self, help: AiHelp) -> &'static str {
        match (self, help) {
            (Self::Explain, _) => {
                "Explain what the student's code does and how it relates to the experiment, in plain words."
            }
            (Self::Hint, _) => {
                "Give one short hint for the next step. Do not give the full answer."
            }
            (Self::WriteCode, _) => {
                "Write the code for the next step as one Python code block, then explain it in two or three sentences."
            }
            (Self::Check, _) => {
                "Check the student's code against the instructions and say what looks right and what may be missing. Do not run anything."
            }
            (Self::FixError, AiHelp::Full) => {
                "Explain the last error and give the corrected code as one Python code block."
            }
            (Self::FixError, _) => {
                "Explain the last error in plain words and say where to look, without writing any code."
            }
        }
    }

    fn proposes_code(self) -> bool {
        matches!(self, Self::WriteCode | Self::FixError)
    }
}

pub(crate) fn allowed(help: AiHelp) -> Vec<Action> {
    match help {
        AiHelp::Full => ALL_ACTIONS.to_vec(),
        AiHelp::Hints => ALL_ACTIONS
            .into_iter()
            .filter(|action| *action != Action::WriteCode)
            .collect(),
        AiHelp::Off => Vec::new(),
    }
}

fn permit(action: Action, help: AiHelp) -> Result<(), Problem> {
    match help {
        AiHelp::Off => Err(Problem::new(
            StatusCode::FORBIDDEN,
            "ai_off",
            "Your mentor has turned off AI help for this experiment.",
        )),
        AiHelp::Hints if action == Action::WriteCode => Err(Problem::new(
            StatusCode::FORBIDDEN,
            "code_not_allowed",
            "In this experiment the AI gives hints and explanations only, not code.",
        )),
        _ => Ok(()),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Brief {
    pub(crate) title: String,
    pub(crate) aim: String,
    pub(crate) instructions: String,
    pub(crate) required_names: Vec<String>,
}

#[derive(Clone, Debug)]
struct Experiment {
    brief: Brief,
    help: AiHelp,
}

pub(crate) struct NotebookPrompt<'a> {
    pub(crate) action: Action,
    pub(crate) help: AiHelp,
    pub(crate) brief: &'a Brief,
    pub(crate) code: &'a str,
    pub(crate) error: Option<&'a str>,
}

impl NotebookPrompt<'_> {
    pub(crate) fn messages(&self) -> Vec<ChatMessage> {
        let mut system = String::from(
            "You are the AI helper inside a student's lab notebook. Use only the experiment instructions, the student's code and the last error below. Never claim to know the mentor's solution or hidden checks.",
        );
        if self.help == AiHelp::Hints {
            system.push_str(
                " This experiment allows hints and explanations only: never write code, code blocks or complete answers.",
            );
        }
        let mut user = String::new();
        if !self.brief.title.is_empty() {
            let _ = writeln!(user, "Experiment: {}", self.brief.title);
        }
        if !self.brief.aim.is_empty() {
            let _ = writeln!(user, "Aim: {}", self.brief.aim);
        }
        if !self.brief.instructions.is_empty() {
            let _ = writeln!(user, "Instructions:\n{}", self.brief.instructions);
        }
        if !self.brief.required_names.is_empty() {
            let _ = writeln!(
                user,
                "Required names: {}",
                self.brief.required_names.join(", ")
            );
        }
        let _ = writeln!(user, "\nStudent's code:\n```python\n{}\n```", self.code);
        if let Some(error) = self.error.filter(|error| !error.trim().is_empty()) {
            let _ = writeln!(user, "\nLast error:\n{error}");
        }
        let _ = write!(user, "\nTask: {}", self.action.task(self.help));
        vec![
            ChatMessage {
                role: Role::System,
                content: system,
                images: Vec::new(),
            },
            ChatMessage {
                role: Role::User,
                content: user,
                images: Vec::new(),
            },
        ]
    }
}

pub(crate) fn first_code_block(text: &str) -> Option<String> {
    let start = text.find("```")?;
    let after = &text[start + 3..];
    let body_start = after.find('\n')? + 1;
    let body = &after[body_start..];
    let end = body.find("```")?;
    let code = body[..end].trim_end().to_owned();
    (!code.trim().is_empty()).then_some(code)
}

pub(crate) fn strip_code(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut fence: Option<&str> = None;
    let mut hidden = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let opener = ["```", "~~~"]
            .into_iter()
            .find(|mark| trimmed.starts_with(mark));
        let code = match (fence, opener) {
            (Some(open), Some(mark)) if open == mark => {
                fence = None;
                true
            }
            (Some(_), _) => true,
            (None, Some(mark)) => {
                fence = Some(mark);
                true
            }
            (None, None) => {
                (line.starts_with("    ") || line.starts_with('\t')) && !trimmed.is_empty()
            }
        };
        if code {
            if !hidden {
                out.push(CODE_LEFT_OUT);
                hidden = true;
            }
        } else {
            out.push(line);
            hidden = false;
        }
    }
    out.join("\n")
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn help_key<S: serde::Serializer>(help: &AiHelp, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(help.key())
}

#[derive(Deserialize)]
pub(crate) struct HelpQuery {
    experiment: Option<Uuid>,
    lab: Option<Uuid>,
}

#[derive(Serialize)]
pub(crate) struct HelpState {
    #[serde(serialize_with = "help_key")]
    help: AiHelp,
    actions: Vec<Action>,
    mark_ai_cells: bool,
}

pub(crate) async fn help(
    Extension(roster): Extension<Batches>,
    Extension(briefs): Extension<Briefs>,
    caller: Caller,
    Query(query): Query<HelpQuery>,
) -> Result<Json<HelpState>, Problem> {
    let settings = defaults(&briefs).await?;
    let help = match query.experiment {
        Some(id) => opened(&briefs, &roster, &caller, id, query.lab).await?.help,
        None => unnamed(&caller, settings.help),
    };
    Ok(Json(HelpState {
        help,
        actions: allowed(help),
        mark_ai_cells: settings.mark_ai_cells,
    }))
}

#[derive(Deserialize)]
pub(crate) struct Ask {
    action: Action,
    #[serde(default)]
    experiment_id: Option<Uuid>,
    #[serde(default)]
    lab_id: Option<Uuid>,
    code: String,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Reply {
    Answered {
        #[serde(serialize_with = "help_key")]
        help: AiHelp,
        answer: String,
        suggestion: Option<String>,
    },
    Busy {
        position: usize,
    },
}

pub(crate) async fn ask(
    Extension(inference): Extension<Inference>,
    Extension(meter): Extension<Meter>,
    Extension(roster): Extension<Batches>,
    Extension(briefs): Extension<Briefs>,
    State(state): State<PluginState>,
    caller: Caller,
    Json(ask): Json<Ask>,
) -> Result<Json<Reply>, Problem> {
    let (brief, help) = match ask.experiment_id {
        Some(id) => {
            let experiment = opened(&briefs, &roster, &caller, id, ask.lab_id).await?;
            (experiment.brief, experiment.help)
        }
        None => (
            Brief::default(),
            unnamed(&caller, defaults(&briefs).await?.help),
        ),
    };
    permit(ask.action, help)?;
    let code = bounded(&ask.code, MAX_CODE_CHARS, "code_too_long", "code")?;
    let error = ask
        .error
        .as_deref()
        .map(|error| bounded(error, MAX_ERROR_CHARS, "error_too_long", "error message"))
        .transpose()?;
    let prompt = NotebookPrompt {
        action: ask.action,
        help,
        brief: &brief,
        code,
        error,
    };
    let answer = match answer(&inference, &meter, &state, &caller, prompt.messages()).await? {
        Answer::Busy(position) => return Ok(Json(Reply::Busy { position })),
        Answer::Text(text) => text,
    };
    Ok(Json(if help == AiHelp::Full {
        let suggestion = ask
            .action
            .proposes_code()
            .then(|| first_code_block(&answer))
            .flatten();
        if let (Some(_), Some(experiment)) = (&suggestion, ask.experiment_id) {
            store::note_suggestion(
                state.db.pool(),
                caller.user().as_uuid(),
                experiment,
                state.clock.now(),
            )
            .await
            .map_err(|_| unavailable())?;
        }
        Reply::Answered {
            help,
            answer,
            suggestion,
        }
    } else {
        Reply::Answered {
            help,
            answer: strip_code(&answer),
            suggestion: None,
        }
    }))
}

#[derive(Deserialize)]
pub(crate) struct QuestionsAsk {
    experiment_id: Uuid,
    code: String,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum QuestionsReply {
    Answered { questions: Vec<String> },
    Busy { position: usize },
}

pub(crate) async fn questions(
    Extension(inference): Extension<Inference>,
    Extension(meter): Extension<Meter>,
    Extension(roster): Extension<Batches>,
    Extension(briefs): Extension<Briefs>,
    State(state): State<PluginState>,
    caller: Caller,
    Json(ask): Json<QuestionsAsk>,
) -> Result<Json<QuestionsReply>, Problem> {
    let experiment = opened(&briefs, &roster, &caller, ask.experiment_id, None).await?;
    permit(Action::Explain, experiment.help)?;
    let code = bounded(&ask.code, MAX_CODE_CHARS, "code_too_long", "code")?;
    let messages = vec![
        ChatMessage {
            role: Role::System,
            content: "You check that a student understands code they accepted from an AI helper. Ask two or three short questions about the code, one per line, each ending with a question mark. Do not answer them and do not write code.".to_owned(),
            images: Vec::new(),
        },
        ChatMessage {
            role: Role::User,
            content: format!(
                "Experiment: {}\n\nAccepted code:\n```python\n{code}\n```",
                experiment.brief.title
            ),
            images: Vec::new(),
        },
    ];
    Ok(Json(
        match answer(&inference, &meter, &state, &caller, messages).await? {
            Answer::Busy(position) => QuestionsReply::Busy { position },
            Answer::Text(text) => QuestionsReply::Answered {
                questions: parse_questions(&text),
            },
        },
    ))
}

pub(crate) fn parse_questions(text: &str) -> Vec<String> {
    strip_code(text)
        .lines()
        .map(|line| {
            line.trim()
                .trim_start_matches(|c: char| {
                    c.is_ascii_digit() || matches!(c, '.' | ')' | '-' | '*' | ' ')
                })
                .trim()
        })
        .filter(|line| line.ends_with('?') && line.chars().count() <= MAX_QUESTION_CHARS)
        .take(MAX_QUESTIONS)
        .map(str::to_owned)
        .collect()
}

#[derive(Deserialize)]
pub(crate) struct Understanding {
    experiment_id: Uuid,
    answers: Vec<QuestionAnswer>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(crate) struct QuestionAnswer {
    question: String,
    answer: String,
}

pub(crate) async fn save_answers(
    Extension(roster): Extension<Batches>,
    Extension(briefs): Extension<Briefs>,
    State(state): State<PluginState>,
    caller: Caller,
    Json(understanding): Json<Understanding>,
) -> Result<StatusCode, Problem> {
    opened(&briefs, &roster, &caller, understanding.experiment_id, None).await?;
    if understanding.answers.is_empty() || understanding.answers.len() > MAX_QUESTIONS {
        return Err(Problem::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_answers",
            "Send between one and three answers.",
        ));
    }
    for pair in &understanding.answers {
        if pair.question.trim().is_empty()
            || pair.question.chars().count() > MAX_QUESTION_CHARS
            || pair.answer.chars().count() > MAX_ANSWER_CHARS
        {
            return Err(Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_answers",
                "Each question needs text and each answer must be under 4000 characters.",
            ));
        }
    }
    let stored = store::notebook_answer_count(
        state.db.pool(),
        caller.user().as_uuid(),
        understanding.experiment_id,
    )
    .await
    .map_err(|_| unavailable())?;
    let adding = i64::try_from(understanding.answers.len()).unwrap_or(i64::MAX);
    if stored.saturating_add(adding) > MAX_STORED_ANSWERS {
        return Err(Problem::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_answers",
            "You have saved the most answers allowed for this experiment.",
        ));
    }
    let pairs: Vec<(&str, &str)> = understanding
        .answers
        .iter()
        .map(|pair| (pair.question.trim(), pair.answer.trim()))
        .collect();
    store::add_notebook_answers(
        state.db.pool(),
        caller.user().as_uuid(),
        understanding.experiment_id,
        &pairs,
        state.clock.now(),
    )
    .await
    .map_err(|_| unavailable())?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct CellCount {
    ai_written: u32,
    total: u32,
}

pub(crate) async fn save_cells(
    Extension(roster): Extension<Batches>,
    Extension(briefs): Extension<Briefs>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(experiment): Path<Uuid>,
    Json(count): Json<CellCount>,
) -> Result<StatusCode, Problem> {
    opened(&briefs, &roster, &caller, experiment, None).await?;
    if count.ai_written > count.total || count.total > 10_000 {
        return Err(Problem::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_cell_count",
            "AI-written cells cannot be more than the cells in the notebook.",
        ));
    }
    store::save_notebook_cells(
        state.db.pool(),
        caller.user().as_uuid(),
        experiment,
        i32::try_from(count.ai_written).unwrap_or(i32::MAX),
        i32::try_from(count.total).unwrap_or(i32::MAX),
        state.clock.now(),
    )
    .await
    .map_err(|_| unavailable())?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn accepted(
    Extension(roster): Extension<Batches>,
    Extension(briefs): Extension<Briefs>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(experiment): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    opened(&briefs, &roster, &caller, experiment, None).await?;
    let counted = store::note_accept(
        state.db.pool(),
        caller.user().as_uuid(),
        experiment,
        state.clock.now(),
    )
    .await
    .map_err(|_| unavailable())?;
    if counted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Problem::new(
            StatusCode::CONFLICT,
            "no_suggestion",
            "There is no AI suggestion waiting to be accepted for this experiment.",
        ))
    }
}

#[derive(Serialize)]
pub(crate) struct BatchUsage {
    students: Vec<StudentUsage>,
}

#[derive(Serialize)]
struct StudentUsage {
    student_id: Uuid,
    display_name: String,
    roll_number: String,
    ai_written: u32,
    total: u32,
    suggested: u32,
    accepted: u32,
    experiments: Vec<ExperimentUsage>,
    answers: Vec<StoredAnswer>,
}

#[derive(Serialize)]
struct ExperimentUsage {
    experiment_id: Uuid,
    title: String,
    ai_written: i32,
    total: i32,
    suggested: i32,
    accepted: i32,
}

pub(crate) async fn batch_usage(
    Extension(roster): Extension<Batches>,
    Extension(briefs): Extension<Briefs>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(batch): Path<Uuid>,
) -> Result<Json<BatchUsage>, Problem> {
    if !caller.holds_on(TEACH_BATCH, Scope::Batch(batch)) {
        return Err(Problem::new(
            StatusCode::FORBIDDEN,
            "not_teaching",
            "Only mentors of this batch can see how much of its notebooks the AI wrote.",
        ));
    }
    let entries = roster
        .students_of(BatchId::from_uuid(batch))
        .await
        .map_err(|_| unavailable())?;
    let published = briefs
        .of_batch(BatchId::from_uuid(batch))
        .await
        .map_err(|_| unavailable())?;
    let ids: Vec<Uuid> = published.iter().map(|experiment| experiment.id).collect();
    let pool = state.db.pool();
    let mut students = Vec::new();
    for entry in entries {
        let Some(person) = entry.person else {
            continue;
        };
        let student = person.as_uuid();
        let counted = store::notebook_cells(pool, student, &ids)
            .await
            .map_err(|_| unavailable())?;
        let experiments: Vec<ExperimentUsage> = published
            .iter()
            .filter_map(|experiment| {
                counted
                    .iter()
                    .find(|cells| cells.experiment_id == experiment.id)
                    .map(|cells| ExperimentUsage {
                        experiment_id: experiment.id,
                        title: experiment.title.clone(),
                        ai_written: cells.ai_written,
                        total: cells.total,
                        suggested: cells.suggested,
                        accepted: cells.accepted,
                    })
            })
            .collect();
        let answers = store::notebook_answers(pool, student, &ids)
            .await
            .map_err(|_| unavailable())?;
        let sum = |pick: fn(&ExperimentUsage) -> i32| {
            experiments
                .iter()
                .map(|usage| u32::try_from(pick(usage)).unwrap_or(0))
                .fold(0_u32, u32::saturating_add)
        };
        students.push(StudentUsage {
            student_id: student,
            display_name: entry.display_name,
            roll_number: entry.roll_number,
            ai_written: sum(|usage| usage.ai_written),
            total: sum(|usage| usage.total),
            suggested: sum(|usage| usage.suggested),
            accepted: sum(|usage| usage.accepted),
            experiments,
            answers,
        });
    }
    Ok(Json(BatchUsage { students }))
}

enum Answer {
    Text(String),
    Busy(usize),
}

async fn answer(
    inference: &Inference,
    meter: &Meter,
    state: &PluginState,
    caller: &Caller,
    messages: Vec<ChatMessage>,
) -> Result<Answer, Problem> {
    if let Some(position) = meter
        .queue_place(state)
        .await
        .map_err(|error| not_metered(&error))?
    {
        return Ok(Answer::Busy(position));
    }
    let (tier, model, _, _) = chosen_model(inference, meter, state, caller, None).await?;
    let mut stream = meter
        .chat(
            state,
            MeteredChat {
                user: caller.user().as_uuid(),
                tier,
                request: ChatRequest {
                    model,
                    messages,
                    max_tokens: MAX_TOKENS,
                    thinking: Thinking::Off,
                    user: None,
                },
            },
        )
        .await
        .map_err(|error| not_metered(&error))?;
    let mut text = String::new();
    while let Some(event) = stream.next().await {
        match event {
            Ok(StreamEvent::Token(token)) => text.push_str(&token),
            Ok(StreamEvent::Finished(_)) => break,
            Err(error) => return Err(refused(&error)),
        }
    }
    Ok(Answer::Text(text))
}

fn bounded<'a>(
    text: &'a str,
    limit: usize,
    code: &'static str,
    what: &str,
) -> Result<&'a str, Problem> {
    let length = text.chars().count();
    if length > limit {
        return Err(Problem::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            code,
            format!(
                "The {what} is {length} characters long; the limit is {limit}. Send a shorter part."
            ),
        ));
    }
    Ok(text)
}

async fn opened(
    briefs: &Briefs,
    roster: &Batches,
    caller: &Caller,
    id: Uuid,
    lab: Option<Uuid>,
) -> Result<Experiment, Problem> {
    let brief = briefs
        .brief(id)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(not_found)?;
    if !caller.holds(CREATE_LABS) {
        let mine = roster
            .batches_of(PersonId::from_uuid(caller.user().as_uuid()))
            .await
            .map_err(|_| unavailable())?;
        if !brief.batches.iter().any(|batch| mine.contains(batch)) {
            return Err(not_found());
        }
        if !briefs
            .in_notebook_of(caller.user().as_uuid(), lab, id)
            .await
            .map_err(|_| unavailable())?
        {
            return Err(not_in_notebook());
        }
    }
    Ok(Experiment {
        help: brief.help,
        brief: Brief {
            title: brief.title,
            aim: brief.aim,
            instructions: brief.instructions,
            required_names: brief.required_names,
        },
    })
}

fn unnamed(caller: &Caller, default: AiHelp) -> AiHelp {
    if caller.holds(CREATE_LABS) {
        default
    } else {
        AiHelp::Off
    }
}

async fn defaults(briefs: &Briefs) -> Result<NotebookAiDefaults, Problem> {
    briefs
        .notebook_ai_defaults()
        .await
        .map_err(|_| unavailable())
}

fn not_found() -> Problem {
    Problem::new(
        StatusCode::NOT_FOUND,
        "experiment_not_found",
        "This experiment is not open to you.",
    )
}

fn not_in_notebook() -> Problem {
    Problem::new(
        StatusCode::FORBIDDEN,
        "experiment_not_in_notebook",
        "The notebook AI helps only with the experiments of the lab notebook you have open.",
    )
}

fn unavailable() -> Problem {
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "notebook_ai_unavailable",
        UNAVAILABLE,
    )
}

#[cfg(test)]
mod tests {
    use studio_ports::experiments::AiHelpLevel as AiHelp;

    use super::{
        Action, Brief, NotebookPrompt, allowed, first_code_block, parse_questions, permit,
        strip_code,
    };

    #[test]
    fn help_levels_decide_the_actions() {
        assert_eq!(allowed(AiHelp::Full).len(), 5);
        assert_eq!(
            allowed(AiHelp::Hints),
            vec![
                Action::Explain,
                Action::Hint,
                Action::Check,
                Action::FixError
            ]
        );
        assert_eq!(allowed(AiHelp::Off), Vec::new());
        assert!(permit(Action::WriteCode, AiHelp::Hints).is_err());
        assert!(permit(Action::FixError, AiHelp::Hints).is_ok());
        assert!(permit(Action::Explain, AiHelp::Off).is_err());
    }

    #[test]
    fn code_blocks_are_found_and_stripped() {
        let answer = "Try this:\n```python\nx = 1\n```\nDone.";
        assert_eq!(first_code_block(answer).as_deref(), Some("x = 1"));
        let stripped = strip_code(answer);
        assert!(!stripped.contains("x = 1"));
        assert!(stripped.starts_with("Try this:"));
        assert!(stripped.ends_with("Done."));
        assert!(!strip_code("a\n```open\nleak").contains("leak"));
        assert!(!strip_code("See:\n~~~\nx = 2\n~~~\nok").contains("x = 2"));
        assert!(!strip_code("See:\n\n    x = 3\n\tprint(x)\nok").contains("x = 3"));
        assert!(!strip_code("\tprint(x)").contains("print"));
    }

    #[test]
    fn questions_are_read_one_per_line() {
        let text =
            "1. What does x hold?\n2) Why loop twice?\nNot a question\n- What if empty?\n4. Extra?";
        assert_eq!(
            parse_questions(text),
            vec!["What does x hold?", "Why loop twice?", "What if empty?"]
        );
    }

    #[test]
    fn the_prompt_holds_only_instructions_code_and_error() {
        let brief = Brief {
            title: "Mean".to_owned(),
            aim: "Average".to_owned(),
            instructions: "Write mean(xs).".to_owned(),
            required_names: vec!["mean".to_owned()],
        };
        let prompt = NotebookPrompt {
            action: Action::Hint,
            help: AiHelp::Hints,
            brief: &brief,
            code: "def mean(xs): pass",
            error: Some("TypeError"),
        };
        let text: String = prompt
            .messages()
            .iter()
            .map(|message| message.content.clone())
            .collect();
        for part in [
            "Write mean(xs).",
            "def mean(xs): pass",
            "TypeError",
            "never write code",
        ] {
            assert!(text.contains(part), "{part}");
        }
    }
}
