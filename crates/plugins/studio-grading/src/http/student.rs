use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use serde::Serialize;
use studio_plugin::{Caller, PluginState, Problem};
use time::OffsetDateTime;

use super::{AssignmentHead, CheckView, FeedbackView, Ports, ScoreView, notebook_download, score};
use crate::domain::{AssignmentId, SubmissionId, SubmissionState};
use crate::extensions::store::Extension as GrantedExtension;
use crate::learning;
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
    extension: Option<MyExtension>,
    latest: Option<MySubmission>,
}

#[derive(Serialize)]
pub struct MyExtension {
    #[serde(with = "time::serde::rfc3339")]
    due_at: OffsetDateTime,
    reason: String,
}

#[derive(Serialize)]
pub struct MySubmission {
    id: SubmissionId,
    #[serde(with = "time::serde::rfc3339")]
    submitted_at: OffsetDateTime,
    late: bool,
    state: SubmissionState,
    detail: Option<String>,
    score: Option<ScoreView>,
    has_executed_notebook: bool,
}

#[derive(Serialize)]
pub struct MyAssignmentPage {
    assignment: AssignmentHead,
    extension: Option<MyExtension>,
    submissions: Vec<MySubmission>,
    result: Option<MyResult>,
}

#[derive(Serialize)]
pub struct MyResult {
    submission_id: SubmissionId,
    checks: Vec<CheckView>,
    feedback: FeedbackView,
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
    Extension(ports): Extension<Ports>,
    caller: Caller,
) -> Result<Json<MyAssignments>, Problem> {
    let assignments = learning::student_assignments(&state, &ports, caller.user())
        .await?
        .into_iter()
        .map(|(assignment, latest, extension)| MyAssignment {
            head: AssignmentHead::from(&assignment),
            extension: extension.map(my_extension),
            latest: latest
                .as_ref()
                .map(|submission| my_submission(&assignment, submission)),
        })
        .collect();
    Ok(Json(MyAssignments { assignments }))
}

pub async fn assignment(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
    Path(id): Path<AssignmentId>,
) -> Result<Json<MyAssignmentPage>, Problem> {
    let page = learning::student_assignment(&state, &ports, caller.user(), id).await?;
    Ok(Json(MyAssignmentPage {
        assignment: AssignmentHead::from(&page.assignment),
        extension: page.extension.map(my_extension),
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
    let submission = learning::submit(&state, &ports, id, caller.user(), notebook.to_vec()).await?;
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
    let submission = learning::own_submission(&state, caller.user(), id).await?;
    let notebook = service::executed_notebook(&ports, submission).await?;
    Ok(notebook_download(id, notebook))
}

fn my_extension(extension: GrantedExtension) -> MyExtension {
    MyExtension {
        due_at: extension.due_at,
        reason: extension.reason,
    }
}

fn my_submission(assignment: &Assignment, submission: &Submission) -> MySubmission {
    MySubmission {
        id: submission.id,
        submitted_at: submission.submitted_at,
        late: submission.late,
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
        feedback: FeedbackView::from(&detail.feedback),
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
