pub mod review;
pub mod student;

use std::sync::Arc;

use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use studio_ports::grading::CheckResult;
use time::OffsetDateTime;

use crate::GradingPorts;
use crate::domain::{AssignmentId, LabId, SubmissionId};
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
    title: String,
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
    waiting: u32,
}

impl From<&Assignment> for AssignmentHead {
    fn from(assignment: &Assignment) -> Self {
        Self {
            assignment_id: assignment.id,
            lab_id: assignment.lab,
            title: assignment.title.clone(),
            time_limit_seconds: assignment.time_limit.seconds(),
            points_possible: assignment.points_possible.get(),
            released_at: assignment.released_at,
        }
    }
}

impl From<&AssignmentSummary> for AssignmentView {
    fn from(summary: &AssignmentSummary) -> Self {
        Self {
            head: AssignmentHead::from(&summary.assignment),
            students: summary.students,
            waiting: summary.waiting,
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
