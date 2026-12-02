use std::collections::HashMap;

use studio_plugin::{PluginState, UserId};
use studio_ports::blobs::BlobKey;
use studio_ports::grading::{CheckResult, GradingRun};
use uuid::Uuid;

use crate::GradingPorts;
use crate::domain::{
    self, AssignmentId, Reason, Setup, SubmissionId, SubmissionState, adjusted_points,
    cleared_notebook,
};
use crate::error::Error;
use crate::jobs;
use crate::store::{self, Adjustment, Assignment, NewAdjustment, NewSubmission, Submission};

pub struct AssignmentSummary {
    pub assignment: Assignment,
    pub students: u32,
    pub waiting: u32,
}

pub struct SubmissionDetail {
    pub submission: Submission,
    pub checks: Vec<CheckResult>,
    pub adjustments: Vec<Adjustment>,
}

pub struct StudentAssignment {
    pub assignment: Assignment,
    pub submissions: Vec<Submission>,
    pub released_result: Option<SubmissionDetail>,
}

pub struct Override<'a> {
    pub submission: SubmissionId,
    pub reviewer: UserId,
    pub points: u32,
    pub reason: &'a str,
    pub request_id: &'a str,
}

pub async fn set_up(
    state: &PluginState,
    ports: &GradingPorts,
    id: AssignmentId,
    setup: Setup,
) -> Result<AssignmentSummary, Error> {
    let checks_key = BlobKey::new(format!(
        "grading/assignments/{id}/checks/{}.py",
        Uuid::now_v7().simple()
    ))?;
    ports
        .blobs
        .put(&checks_key, setup.checks.as_bytes().to_vec())
        .await?;
    store::save_setup(
        state.db.pool(),
        id,
        &setup,
        checks_key.as_str(),
        state.clock.now(),
    )
    .await?;
    summary(state, id).await
}

pub async fn summaries(state: &PluginState) -> Result<Vec<AssignmentSummary>, Error> {
    let pool = state.db.pool();
    let counts: HashMap<AssignmentId, (u32, u32)> = store::submission_counts(pool)
        .await?
        .into_iter()
        .map(|counts| (counts.assignment, (counts.students, counts.waiting)))
        .collect();
    Ok(store::assignments(pool)
        .await?
        .into_iter()
        .map(|assignment| {
            let (students, waiting) = counts.get(&assignment.id).copied().unwrap_or_default();
            AssignmentSummary {
                assignment,
                students,
                waiting,
            }
        })
        .collect())
}

pub async fn summary(state: &PluginState, id: AssignmentId) -> Result<AssignmentSummary, Error> {
    summaries(state)
        .await?
        .into_iter()
        .find(|summary| summary.assignment.id == id)
        .ok_or(Error::NoSuchAssignment)
}

pub async fn release(
    state: &PluginState,
    id: AssignmentId,
    by: UserId,
) -> Result<AssignmentSummary, Error> {
    store::release(state.db.pool(), id, by, state.clock.now())
        .await?
        .ok_or(Error::NoSuchAssignment)?;
    summary(state, id).await
}

pub async fn submit(
    state: &PluginState,
    ports: &GradingPorts,
    assignment: AssignmentId,
    student: UserId,
    notebook: Vec<u8>,
) -> Result<SubmissionId, Error> {
    let pool = state.db.pool();
    store::assignment(pool, assignment)
        .await?
        .ok_or(Error::NoSuchAssignment)?;
    cleared_notebook(&notebook)?;
    let id = SubmissionId::generate();
    let notebook_key = BlobKey::new(format!("grading/submissions/{id}/submitted.ipynb"))?;
    ports.blobs.put(&notebook_key, notebook).await?;
    let now = state.clock.now();
    let mut transaction = pool.begin().await?;
    store::insert_submission(
        &mut *transaction,
        &NewSubmission {
            id,
            assignment,
            student,
            notebook_key: notebook_key.as_str(),
            at: now,
        },
    )
    .await?;
    jobs::enqueue(&mut transaction, id, now).await?;
    transaction.commit().await?;
    Ok(id)
}

pub async fn grade(
    state: &PluginState,
    ports: &GradingPorts,
    id: SubmissionId,
) -> Result<(), Error> {
    let pool = state.db.pool();
    let submission = store::submission(pool, id)
        .await?
        .ok_or(Error::NoSuchSubmission)?;
    if submission.state != SubmissionState::Queued {
        return Ok(());
    }
    let assignment = store::assignment(pool, submission.assignment)
        .await?
        .ok_or(Error::NoSuchAssignment)?;
    let submitted = ports
        .blobs
        .get(&BlobKey::new(submission.notebook_key)?)
        .await?;
    let run = GradingRun {
        notebook: cleared_notebook(&submitted)?,
        checks: ports
            .blobs
            .get(&BlobKey::new(assignment.checks_key)?)
            .await?,
        time_limit: assignment.time_limit,
    };
    let outcome = ports.runner.grade(&run).await?;
    let executed_key = match outcome.executed() {
        Some(executed) => {
            let key = BlobKey::new(format!(
                "grading/submissions/{id}/runs/{}/executed.ipynb",
                Uuid::now_v7().simple()
            ))?;
            ports.blobs.put(&key, executed.to_vec()).await?;
            Some(key)
        }
        None => None,
    };
    let grade = domain::grade(&outcome, assignment.points_possible, assignment.time_limit);
    let mut transaction = pool.begin().await?;
    store::record_grade(
        &mut transaction,
        id,
        &grade,
        executed_key.as_ref().map(BlobKey::as_str),
        state.clock.now(),
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

pub async fn adjust(
    state: &PluginState,
    adjustment: Override<'_>,
) -> Result<SubmissionDetail, Error> {
    let reason = Reason::new(adjustment.reason)?;
    let pool = state.db.pool();
    let submission = store::submission(pool, adjustment.submission)
        .await?
        .ok_or(Error::NoSuchSubmission)?;
    let possible = submission.points_possible.ok_or(Error::NotGraded)?;
    store::insert_adjustment(
        pool,
        &NewAdjustment {
            submission: submission.id,
            reviewer: adjustment.reviewer,
            points: adjusted_points(adjustment.points, possible)?,
            reason: reason.as_str(),
            request_id: adjustment.request_id,
            at: state.clock.now(),
        },
    )
    .await?;
    detail(state, submission.id).await
}

pub async fn latest_submissions(
    state: &PluginState,
    assignment: AssignmentId,
) -> Result<(AssignmentSummary, Vec<Submission>), Error> {
    let summary = summary(state, assignment).await?;
    let submissions = store::latest_submissions(state.db.pool(), assignment).await?;
    Ok((summary, submissions))
}

pub async fn detail(state: &PluginState, id: SubmissionId) -> Result<SubmissionDetail, Error> {
    let pool = state.db.pool();
    let submission = store::submission(pool, id)
        .await?
        .ok_or(Error::NoSuchSubmission)?;
    Ok(SubmissionDetail {
        checks: store::checks(pool, id).await?,
        adjustments: store::adjustments(pool, id).await?,
        submission,
    })
}

pub async fn student_assignments(
    state: &PluginState,
    student: UserId,
) -> Result<Vec<(Assignment, Option<Submission>)>, Error> {
    let pool = state.db.pool();
    let mut latest: HashMap<AssignmentId, Submission> = HashMap::new();
    for submission in store::student_submissions(pool, student).await? {
        latest.entry(submission.assignment).or_insert(submission);
    }
    Ok(store::assignments(pool)
        .await?
        .into_iter()
        .map(|assignment| {
            let submission = latest.remove(&assignment.id);
            (assignment, submission)
        })
        .collect())
}

pub async fn student_assignment(
    state: &PluginState,
    student: UserId,
    id: AssignmentId,
) -> Result<StudentAssignment, Error> {
    let pool = state.db.pool();
    let assignment = store::assignment(pool, id)
        .await?
        .ok_or(Error::NoSuchAssignment)?;
    let submissions: Vec<Submission> = store::student_submissions(pool, student)
        .await?
        .into_iter()
        .filter(|submission| submission.assignment == id)
        .collect();
    let released_result = match submissions.first() {
        Some(latest)
            if assignment.released_at.is_some() && latest.state != SubmissionState::Queued =>
        {
            Some(detail(state, latest.id).await?)
        }
        _ => None,
    };
    Ok(StudentAssignment {
        assignment,
        submissions,
        released_result,
    })
}

pub async fn executed_notebook(
    state: &PluginState,
    ports: &GradingPorts,
    id: SubmissionId,
    owner: Option<UserId>,
) -> Result<Vec<u8>, Error> {
    let submission = store::submission(state.db.pool(), id)
        .await?
        .filter(|submission| owner.is_none_or(|owner| submission.student == owner))
        .ok_or(Error::NoSuchSubmission)?;
    let key = submission.executed_key.ok_or(Error::NoExecutedNotebook)?;
    Ok(ports.blobs.get(&BlobKey::new(key)?).await?)
}

pub async fn names(state: &PluginState) -> Result<HashMap<UserId, String>, Error> {
    Ok(studio_auth::service::users(state.db.pool())
        .await?
        .into_iter()
        .map(|user| (UserId::from_uuid(user.id.as_uuid()), user.display_name))
        .collect())
}
