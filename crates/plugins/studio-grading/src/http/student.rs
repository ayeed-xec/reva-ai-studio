use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use serde::Serialize;
use studio_plugin::{Caller, PluginState, Problem};
use time::OffsetDateTime;

use super::{AssignmentHead, CheckView, Ports, ScoreView, notebook_download, score};
use crate::domain::{AssignmentId, SubmissionId, SubmissionState};
use crate::service::{self, SubmissionDetail};
use crate::store::{Assignment, Submission};

#[derive(Serialize)]
pub struct MyAssignments {
    assignments: Vec<MyAssignment>,
}

#[derive(Serialize)]
pub struct MyAssignment {
    #[serde(flatten)]
    head: AssignmentHead,
    latest: Option<MySubmission>,
}

#[derive(Serialize)]
pub struct MySubmission {
    id: SubmissionId,
    #[serde(with = "time::serde::rfc3339")]
    submitted_at: OffsetDateTime,
    state: SubmissionState,
    detail: Option<String>,
    score: Option<ScoreView>,
    has_executed_notebook: bool,
}

#[derive(Serialize)]
pub struct MyAssignmentPage {
    assignment: AssignmentHead,
    submissions: Vec<MySubmission>,
    result: Option<MyResult>,
}

#[derive(Serialize)]
pub struct MyResult {
    submission_id: SubmissionId,
    checks: Vec<CheckView>,
    adjustments: Vec<AdjustmentNote>,
}

#[derive(Serialize)]
pub struct AdjustmentNote {
    points: u32,
    reason: String,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
}

#[derive(Serialize)]
pub struct Submitted {
    id: SubmissionId,
    state: SubmissionState,
}

pub async fn assignments(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<MyAssignments>, Problem> {
    let assignments = service::student_assignments(&state, caller.user())
        .await?
        .iter()
        .map(|(assignment, latest)| MyAssignment {
            head: AssignmentHead::from(assignment),
            latest: latest
                .as_ref()
                .map(|submission| my_submission(assignment, submission)),
        })
        .collect();
    Ok(Json(MyAssignments { assignments }))
}

pub async fn assignment(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<AssignmentId>,
) -> Result<Json<MyAssignmentPage>, Problem> {
    let page = service::student_assignment(&state, caller.user(), id).await?;
    Ok(Json(MyAssignmentPage {
        assignment: AssignmentHead::from(&page.assignment),
        submissions: page
            .submissions
            .iter()
            .map(|submission| my_submission(&page.assignment, submission))
            .collect(),
        result: page.released_result.map(my_result),
    }))
}

pub async fn submit(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
    Path(id): Path<AssignmentId>,
    notebook: Bytes,
) -> Result<(StatusCode, Json<Submitted>), Problem> {
    let submission = service::submit(&state, &ports, id, caller.user(), notebook.to_vec()).await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(Submitted {
            id: submission,
            state: SubmissionState::Queued,
        }),
    ))
}

pub async fn executed(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
    Path(id): Path<SubmissionId>,
) -> Result<Response, Problem> {
    let notebook = service::executed_notebook(&state, &ports, id, Some(caller.user())).await?;
    Ok(notebook_download(id, notebook))
}

fn my_submission(assignment: &Assignment, submission: &Submission) -> MySubmission {
    MySubmission {
        id: submission.id,
        submitted_at: submission.submitted_at,
        state: submission.state,
        detail: submission.detail.clone(),
        score: assignment.released_at.and_then(|_| score(submission)),
        has_executed_notebook: submission.executed_key.is_some(),
    }
}

fn my_result(detail: SubmissionDetail) -> MyResult {
    MyResult {
        submission_id: detail.submission.id,
        checks: detail.checks.iter().map(CheckView::from).collect(),
        adjustments: detail
            .adjustments
            .into_iter()
            .map(|adjustment| AdjustmentNote {
                points: adjustment.points,
                reason: adjustment.reason,
                at: adjustment.at,
            })
            .collect(),
    }
}
