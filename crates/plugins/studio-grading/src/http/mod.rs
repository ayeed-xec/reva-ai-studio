pub mod review;
pub mod student;

use std::sync::Arc;

use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use studio_plugin::Caller;
use studio_ports::grading::CheckResult;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::GradingPorts;
use crate::domain::{AssignmentId, Duty, LabId, SubmissionId};
use crate::feedback::Feedback;
use crate::service::AssignmentSummary;
use crate::store::{Assignment, Submission};

pub type Ports = Arc<GradingPorts>;

pub const LONGEST_NOTEBOOK: usize = 16 * 1024 * 1024;

#[derive(Serialize)]
pub struct ScoreView {
    points: u32,
    points_possible: u32,
}

#[derive(Serialize)]
pub struct CheckView {
    name: String,
    points: u32,
    passed: bool,
    message: String,
}

#[derive(Serialize)]
pub struct AssignmentHead {
    assignment_id: AssignmentId,
    lab_id: LabId,
    batch_id: Uuid,
    title: String,
    #[serde(with = "time::serde::rfc3339")]
    due_at: OffsetDateTime,
    time_limit_seconds: u32,
    points_possible: u32,
    #[serde(with = "time::serde::rfc3339::option")]
    released_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
pub struct AssignmentView {
    #[serde(flatten)]
    head: AssignmentHead,
    students: u32,
    enrolled: u32,
    waiting: u32,
    can_release: bool,
    can_extend: bool,
}

#[derive(Serialize)]
pub struct FeedbackView {
    first_failing_check: Option<FailedCheckView>,
    crash: Option<CrashView>,
}

#[derive(Serialize)]
pub struct FailedCheckView {
    position: usize,
    name: String,
    message: String,
    hint: Option<String>,
    text: String,
}

#[derive(Serialize)]
pub struct CrashView {
    cell: usize,
    error: String,
    message: String,
    text: String,
}

impl From<&Feedback> for FeedbackView {
    fn from(feedback: &Feedback) -> Self {
        Self {
            first_failing_check: feedback.first_failing_check.as_ref().map(|check| {
                FailedCheckView {
                    position: check.position,
                    name: check.name.clone(),
                    message: check.message.clone(),
                    hint: check.hint.clone(),
                    text: check.text(),
                }
            }),
            crash: feedback.crash.as_ref().map(|crash| CrashView {
                cell: crash.cell,
                error: crash.error.clone(),
                message: crash.message.clone(),
                text: crash.text(),
            }),
        }
    }
}

impl From<&Assignment> for AssignmentHead {
    fn from(assignment: &Assignment) -> Self {
        Self {
            assignment_id: assignment.id,
            lab_id: assignment.lab,
            batch_id: assignment.batch,
            title: assignment.title.clone(),
            due_at: assignment.due_at,
            time_limit_seconds: assignment.time_limit.seconds(),
            points_possible: assignment.points_possible.get(),
            released_at: assignment.released_at,
        }
    }
}

impl AssignmentView {
    pub fn seen_by(summary: &AssignmentSummary, caller: &Caller) -> Self {
        Self {
            head: AssignmentHead::from(&summary.assignment),
            students: summary.students,
            enrolled: summary.enrolled,
            waiting: summary.waiting,
            can_release: summary.assignment.taught_by(caller, Duty::Release),
            can_extend: summary.assignment.taught_by(caller, Duty::Extend),
        }
    }
}

impl From<&CheckResult> for CheckView {
    fn from(check: &CheckResult) -> Self {
        Self {
            name: check.name.clone(),
            points: check.points,
            passed: check.passed,
            message: check.message.clone(),
        }
    }
}

pub fn score(submission: &Submission) -> Option<ScoreView> {
    let possible = submission.points_possible?;
    Some(ScoreView {
        points: submission
            .adjusted_points
            .or(submission.points_earned)
            .unwrap_or_default(),
        points_possible: possible.get(),
    })
}

pub fn notebook_download(id: SubmissionId, notebook: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/x-ipynb+json".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"executed-{id}.ipynb\""),
            ),
        ],
        notebook,
    )
        .into_response()
}
