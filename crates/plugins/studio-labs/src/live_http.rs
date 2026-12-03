use std::num::NonZeroU32;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use studio_ports::live_class::{ModelUse, WorkProgress};
use studio_ports::roster::Roster;

use crate::domain::ClassSlotId;
use crate::http::ClassSlotBody;
use crate::live::{self, LiveClass, LivePorts, Standing};

pub(crate) type Work = Arc<dyn WorkProgress>;
pub(crate) type Model = Arc<dyn ModelUse>;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Progress {
    Done,
    Working,
    Stuck,
    NotSignedIn,
}

#[derive(Serialize)]
pub(crate) struct LiveStudentBody {
    roll_number: String,
    name: String,
    here: bool,
    model_requests: u32,
    progress: Progress,
    graded_labs: u32,
    labs: u32,
}

#[derive(Serialize)]
pub(crate) struct AnswerLength {
    usual_tokens: u32,
    class_tokens: Option<u32>,
    current_tokens: u32,
}

#[derive(Serialize)]
pub(crate) struct LiveClassBody {
    class_session: ClassSlotBody,
    running: bool,
    on_class_list: u32,
    here_now: u32,
    not_signed_in: u32,
    done: u32,
    working: u32,
    stuck: u32,
    waiting_for_model: u32,
    answer_length: AnswerLength,
    students: Vec<LiveStudentBody>,
}

#[derive(Deserialize)]
pub(crate) struct NewAnswerLength {
    answer_tokens: NonZeroU32,
}

impl LiveClassBody {
    fn of(class: &LiveClass) -> Self {
        let tally = class.tally();
        Self {
            class_session: ClassSlotBody::of(&class.slot),
            running: class.running,
            on_class_list: tally.on_class_list,
            here_now: tally.here,
            not_signed_in: tally.not_signed_in,
            done: tally.done,
            working: tally.working,
            stuck: tally.stuck,
            waiting_for_model: class.waiting,
            answer_length: AnswerLength {
                usual_tokens: class.usual_answer_tokens.get(),
                class_tokens: class.class_answer_tokens.map(NonZeroU32::get),
                current_tokens: class.current_answer_tokens().get(),
            },
            students: class
                .students
                .iter()
                .map(|student| LiveStudentBody {
                    roll_number: student.entry.roll_number.clone(),
                    name: student.entry.display_name.clone(),
                    here: student.here,
                    model_requests: student.requests,
                    progress: match student.standing {
                        Standing::Done => Progress::Done,
                        Standing::Working => Progress::Working,
                        Standing::Stuck => Progress::Stuck,
                        Standing::NotSignedIn => Progress::NotSignedIn,
                    },
                    graded_labs: student.graded,
                    labs: student.expected,
                })
                .collect(),
        }
    }
}

pub(crate) async fn live_class(
    State(state): State<PluginState>,
    Extension(roster): Extension<Arc<dyn Roster>>,
    Extension(work): Extension<Work>,
    Extension(model): Extension<Model>,
    caller: Caller,
    Path(slot): Path<ClassSlotId>,
) -> Result<Json<LiveClassBody>, Problem> {
    let ports = LivePorts {
        roster: roster.as_ref(),
        work: work.as_ref(),
        model: model.as_ref(),
    };
    let class = live::watch(&state, &caller, &ports, slot).await?;
    Ok(Json(LiveClassBody::of(&class)))
}

pub(crate) async fn set_answer_length(
    State(state): State<PluginState>,
    Extension(model): Extension<Model>,
    caller: Caller,
    Path(slot): Path<ClassSlotId>,
    Json(body): Json<NewAnswerLength>,
) -> Result<StatusCode, Problem> {
    live::set_answer_length(&state, &caller, model.as_ref(), slot, body.answer_tokens).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn restore_answer_length(
    State(state): State<PluginState>,
    Extension(model): Extension<Model>,
    caller: Caller,
    Path(slot): Path<ClassSlotId>,
) -> Result<StatusCode, Problem> {
    live::restore_answer_length(&state, &caller, model.as_ref(), slot).await?;
    Ok(StatusCode::NO_CONTENT)
}
