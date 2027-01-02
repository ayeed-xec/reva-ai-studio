use std::collections::HashMap;
use std::num::NonZeroU32;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem, UserId};
use studio_ports::roster::RosterEntry;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{AssignmentView, CheckView, FeedbackView, Ports, notebook_download};
use crate::domain::{AssignmentId, LabId, Setup, SubmissionId, SubmissionState};
use crate::error::Error;
use crate::export::{batch_csv, grades_csv};
use crate::extensions::store::Extension as GrantedExtension;
use crate::extensions::{self, ExtensionRequest};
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
    not_submitted: Vec<WaitingStudent>,
    extensions: Vec<ExtensionView>,
}

#[derive(Serialize)]
pub struct WaitingStudent {
    student_id: Option<UserId>,
    roll_number: String,
    display_name: String,
    email: String,
}

#[derive(Serialize)]
pub struct ExtensionView {
    student_id: UserId,
    student_name: String,
    #[serde(with = "time::serde::rfc3339")]
    due_at: OffsetDateTime,
    reason: String,
    granted_by_name: String,
}

#[derive(Serialize)]
pub struct ReviewRow {
    id: SubmissionId,
    student_id: UserId,
    student_name: String,
    #[serde(with = "time::serde::rfc3339")]
    submitted_at: OffsetDateTime,
    late: bool,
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
    feedback: FeedbackView,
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

#[derive(Deserialize)]
pub struct ExtensionBody {
    #[serde(with = "time::serde::rfc3339")]
    due_at: OffsetDateTime,
    reason: String,
}

pub async fn assignments(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
) -> Result<Json<AssignmentList>, Problem> {
    let assignments = service::summaries(&state, &ports, &caller)
        .await?
        .iter()
        .map(|summary| AssignmentView::seen_by(summary, &caller))
        .collect();
    Ok(Json(AssignmentList { assignments }))
}

pub async fn change_settings(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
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
    let summary = service::change_settings(&state, &ports, &caller, id, setup).await?;
    Ok(Json(AssignmentView::seen_by(&summary, &caller)))
}

pub async fn submissions(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
    Path(id): Path<AssignmentId>,
) -> Result<Json<ReviewPage>, Problem> {
    let sheet = service::review_sheet(&state, &ports, &caller, id).await?;
    let names = service::names(&state).await?;
    let mut rows: Vec<ReviewRow> = sheet
        .submissions
        .iter()
        .map(|submission| review_row(submission, &names))
        .collect();
    rows.sort_by(|left, right| left.student_name.cmp(&right.student_name));
    Ok(Json(ReviewPage {
        assignment: AssignmentView::seen_by(&sheet.summary, &caller),
        submissions: rows,
        not_submitted: sheet.not_submitted.into_iter().map(waiting).collect(),
        extensions: sheet
            .extensions
            .into_iter()
            .map(|extension| extension_view(extension, &names))
            .collect(),
    }))
}

pub async fn release(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
    Path(id): Path<AssignmentId>,
) -> Result<Json<AssignmentView>, Problem> {
    let summary = service::release(&state, &ports, &caller, id).await?;
    Ok(Json(AssignmentView::seen_by(&summary, &caller)))
}

pub async fn extend(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
    Path((id, student)): Path<(AssignmentId, UserId)>,
    Json(body): Json<ExtensionBody>,
) -> Result<Json<ExtensionView>, Problem> {
    let extension = extensions::extend(
        &state,
        &ports,
        &caller,
        ExtensionRequest {
            assignment: id,
            student,
            due_at: body.due_at,
            reason: &body.reason,
        },
    )
    .await?;
    let names = service::names(&state).await?;
    Ok(Json(extension_view(extension, &names)))
}

pub async fn grades(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
    Path(id): Path<AssignmentId>,
) -> Result<Response, Problem> {
    let marks = service::marks(&state, &caller, id).await?;
    let class = service::class_list(&ports, marks.assignment.batch).await?;
    let people = service::people(&state).await?;
    Ok(csv_download(
        &id.to_string(),
        grades_csv(&marks, class, &people),
    ))
}

pub async fn batch_grades(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
    Path(batch): Path<Uuid>,
) -> Result<Response, Problem> {
    let labs = service::batch_marks(&state, &caller, batch).await?;
    let class = service::class_list(&ports, batch).await?;
    let people = service::people(&state).await?;
    Ok(csv_download(
        &format!("batch-{batch}"),
        batch_csv(&labs, class, &people),
    ))
}

fn csv_download(name: &str, csv: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"grades-{name}.csv\""),
            ),
        ],
        csv,
    )
        .into_response()
}

pub async fn submission(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
    caller: Caller,
    Path(id): Path<SubmissionId>,
) -> Result<Json<SubmissionView>, Problem> {
    service::reviewed_submission(&state, &caller, id).await?;
    let detail = service::detail(&state, &ports, id).await?;
    let names = service::names(&state).await?;
    Ok(Json(submission_view(detail, &names)))
}

pub async fn adjust(
    State(state): State<PluginState>,
    Extension(ports): Extension<Ports>,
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
        &ports,
        Override {
            submission: id,
            reviewer: &caller,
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
    caller: Caller,
    Path(id): Path<SubmissionId>,
) -> Result<Response, Problem> {
    let submission = service::reviewed_submission(&state, &caller, id).await?;
    let notebook = service::executed_notebook(&ports, submission).await?;
    Ok(notebook_download(id, notebook))
}

fn name_of(names: &HashMap<UserId, String>, user: UserId) -> String {
    names
        .get(&user)
        .cloned()
        .unwrap_or_else(|| "Unknown person".to_owned())
}

fn waiting(entry: RosterEntry) -> WaitingStudent {
    WaitingStudent {
        student_id: entry
            .person
            .map(|person| UserId::from_uuid(person.as_uuid())),
        roll_number: entry.roll_number,
        display_name: entry.display_name,
        email: entry.email,
    }
}

fn extension_view(extension: GrantedExtension, names: &HashMap<UserId, String>) -> ExtensionView {
    ExtensionView {
        student_id: extension.student,
        student_name: name_of(names, extension.student),
        due_at: extension.due_at,
        reason: extension.reason,
        granted_by_name: name_of(names, extension.granted_by),
    }
}

fn review_row(submission: &Submission, names: &HashMap<UserId, String>) -> ReviewRow {
    ReviewRow {
        id: submission.id,
        student_id: submission.student,
        student_name: name_of(names, submission.student),
        submitted_at: submission.submitted_at,
        late: submission.late,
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
        feedback: FeedbackView::from(&detail.feedback),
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
