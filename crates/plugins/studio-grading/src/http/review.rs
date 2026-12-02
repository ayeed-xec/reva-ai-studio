use std::collections::HashMap;
use std::num::NonZeroU32;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem, UserId};
use time::OffsetDateTime;

use super::{AssignmentView, CheckView, Ports, notebook_download};
use crate::domain::{AssignmentId, LabId, Setup, SubmissionId, SubmissionState};
use crate::error::Error;
use crate::export::grades_csv;
use crate::service::{self, Override, SubmissionDetail};
use crate::store::Submission;

const REQUEST_ID: &str = "x-request-id";

#[derive(Serialize)]
pub struct AssignmentList {
    assignments: Vec<AssignmentView>,
}

#[derive(Deserialize)]
pub struct SetupRequest {
    lab_id: LabId,
    title: String,
    checks: String,
    time_limit_seconds: u32,
    points_possible: u32,
}

#[derive(Serialize)]
pub struct ReviewPage {
    assignment: AssignmentView,
    submissions: Vec<ReviewRow>,
}

#[derive(Serialize)]
pub struct ReviewRow {
    id: SubmissionId,
    student_id: UserId,
    student_name: String,
    #[serde(with = "time::serde::rfc3339")]
    submitted_at: OffsetDateTime,
    state: SubmissionState,
    points_from_checks: Option<u32>,
    points: Option<u32>,
    points_possible: Option<u32>,
    adjusted: bool,
}

#[derive(Serialize)]
pub struct SubmissionView {
    #[serde(flatten)]
    row: ReviewRow,
    assignment_id: AssignmentId,
    #[serde(with = "time::serde::rfc3339::option")]
    graded_at: Option<OffsetDateTime>,
    detail: Option<String>,
    has_executed_notebook: bool,
    checks: Vec<CheckView>,
    adjustments: Vec<AdjustmentView>,
}

#[derive(Serialize)]
pub struct AdjustmentView {
    points: u32,
    reason: String,
    reviewer_name: String,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
}

#[derive(Deserialize)]
pub struct OverrideRequest {
    points: u32,
    reason: String,
}

pub async fn assignments(
    State(state): State<PluginState>,
) -> Result<Json<AssignmentList>, Problem> {
    let assignments = service::summaries(&state)
        .await?
        .iter()
        .map(AssignmentView::from)
        .collect();
    Ok(Json(AssignmentList { assignments }))
}

pub async fn set_up(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    Path(id): Path<AssignmentId>,
    Json(request): Json<SetupRequest>,
) -> Result<Json<AssignmentView>, Problem> {
    let setup = Setup::new(
        request.lab_id,
        &request.title,
        request.checks,
        request.time_limit_seconds,
        request.points_possible,
    )
    .map_err(Error::from)?;
    let summary = service::set_up(&state, &ports, id, setup).await?;
    Ok(Json(AssignmentView::from(&summary)))
}

pub async fn submissions(
    State(state): State<PluginState>,
    Path(id): Path<AssignmentId>,
) -> Result<Json<ReviewPage>, Problem> {
    let (summary, submissions) = service::latest_submissions(&state, id).await?;
    let names = service::names(&state).await?;
    let mut rows: Vec<ReviewRow> = submissions
        .iter()
        .map(|submission| review_row(submission, &names))
        .collect();
    rows.sort_by(|left, right| left.student_name.cmp(&right.student_name));
    Ok(Json(ReviewPage {
        assignment: AssignmentView::from(&summary),
        submissions: rows,
    }))
}

pub async fn release(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<AssignmentId>,
) -> Result<Json<AssignmentView>, Problem> {
    let summary = service::release(&state, id, caller.user()).await?;
    Ok(Json(AssignmentView::from(&summary)))
}

pub async fn grades(
    State(state): State<PluginState>,
    Path(id): Path<AssignmentId>,
) -> Result<Response, Problem> {
    let (_, submissions) = service::latest_submissions(&state, id).await?;
    let names = service::names(&state).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"grades-{id}.csv\""),
            ),
        ],
        grades_csv(&submissions, &names),
    )
        .into_response())
}

pub async fn submission(
    State(state): State<PluginState>,
    Path(id): Path<SubmissionId>,
) -> Result<Json<SubmissionView>, Problem> {
    let detail = service::detail(&state, id).await?;
    let names = service::names(&state).await?;
    Ok(Json(submission_view(detail, &names)))
}

pub async fn adjust(
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    Path(id): Path<SubmissionId>,
    Json(request): Json<OverrideRequest>,
) -> Result<Json<SubmissionView>, Problem> {
    let request_id = headers
        .get(REQUEST_ID)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let detail = service::adjust(
        &state,
        Override {
            submission: id,
            reviewer: caller.user(),
            points: request.points,
            reason: &request.reason,
            request_id,
        },
    )
    .await?;
    let names = service::names(&state).await?;
    Ok(Json(submission_view(detail, &names)))
}

pub async fn executed(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    Path(id): Path<SubmissionId>,
) -> Result<Response, Problem> {
    let notebook = service::executed_notebook(&state, &ports, id, None).await?;
    Ok(notebook_download(id, notebook))
}

fn name_of(names: &HashMap<UserId, String>, user: UserId) -> String {
    names
        .get(&user)
        .cloned()
        .unwrap_or_else(|| "Unknown person".to_owned())
}

fn review_row(submission: &Submission, names: &HashMap<UserId, String>) -> ReviewRow {
    ReviewRow {
        id: submission.id,
        student_id: submission.student,
        student_name: name_of(names, submission.student),
        submitted_at: submission.submitted_at,
        state: submission.state,
        points_from_checks: submission.points_earned,
        points: submission.adjusted_points.or(submission.points_earned),
        points_possible: submission.points_possible.map(NonZeroU32::get),
        adjusted: submission.adjusted_points.is_some(),
    }
}

fn submission_view(detail: SubmissionDetail, names: &HashMap<UserId, String>) -> SubmissionView {
    SubmissionView {
        row: review_row(&detail.submission, names),
        assignment_id: detail.submission.assignment,
        graded_at: detail.submission.graded_at,
        detail: detail.submission.detail.clone(),
        has_executed_notebook: detail.submission.executed_key.is_some(),
        checks: detail.checks.iter().map(CheckView::from).collect(),
        adjustments: detail
            .adjustments
            .into_iter()
            .map(|adjustment| AdjustmentView {
                points: adjustment.points,
                reason: adjustment.reason,
                reviewer_name: name_of(names, adjustment.reviewer),
                at: adjustment.at,
            })
            .collect(),
    }
}
