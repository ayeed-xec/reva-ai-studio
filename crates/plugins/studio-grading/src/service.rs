use std::collections::{HashMap, HashSet};

use studio_plugin::events::teaching::{GradesReleased, SetUpGrading};
use studio_plugin::{Caller, PluginState, Scope, UserId};
use studio_ports::blobs::BlobKey;
use studio_ports::grading::{CheckResult, GradingRun};
use studio_ports::roster::{BatchId, RosterEntry};
use uuid::Uuid;

use crate::GradingPorts;
use crate::checks::{self, points_possible};
use crate::domain::{
    self, AssignmentId, DEFAULT_TIME_LIMIT_SECONDS, Duty, LabId, Reason, Setup, SubmissionId,
    SubmissionState, adjusted_points, cleared_notebook,
};
use crate::error::Error;
use crate::extensions::store::{self as extensions, Extension};
use crate::feedback::{self, Feedback};
use crate::store::{self, Adjustment, Assignment, NewAdjustment, Publication, Submission};

pub struct AssignmentSummary {
    pub assignment: Assignment,
    pub students: u32,
    pub waiting: u32,
    pub enrolled: u32,
}

pub struct ReviewSheet {
    pub summary: AssignmentSummary,
    pub submissions: Vec<Submission>,
    pub not_submitted: Vec<RosterEntry>,
    pub extensions: Vec<Extension>,
}

pub struct SubmissionDetail {
    pub submission: Submission,
    pub checks: Vec<CheckResult>,
    pub adjustments: Vec<Adjustment>,
    pub feedback: Feedback,
}

pub struct Override<'a> {
    pub submission: SubmissionId,
    pub reviewer: &'a Caller,
    pub points: u32,
    pub reason: &'a str,
    pub request_id: &'a str,
}

impl Assignment {
    pub fn taught_by(&self, caller: &Caller, duty: Duty) -> bool {
        let permission = duty.permission();
        caller.holds_on(permission, Scope::Batch(self.batch))
            || caller.holds_on(permission, Scope::Lab(self.lab.as_uuid()))
    }
}

pub async fn set_up(
    state: &PluginState,
    ports: &GradingPorts,
    published: SetUpGrading,
) -> Result<(), Error> {
    let id = AssignmentId::from_uuid(published.assignment);
    let known = store::assignment(state.db.pool(), id).await?.is_some();
    if known && !published.replaces_checks {
        return Ok(());
    }
    let source = ports
        .blobs
        .get(&BlobKey::new(published.checks_key)?)
        .await?;
    let checks = String::from_utf8_lossy(&source).into_owned();
    let points = points_possible(&checks::declared(&checks));
    let setup = Setup::new(
        LabId::from_uuid(published.lab),
        &published.title,
        checks,
        DEFAULT_TIME_LIMIT_SECONDS,
        points.get(),
    )?;
    let checks_key = kept_checks(ports, id, &setup).await?;
    if known {
        store::replace_checks(
            state.db.pool(),
            id,
            &setup,
            checks_key.as_str(),
            state.clock.now(),
        )
        .await?;
        return Ok(());
    }
    store::save_publication(
        state.db.pool(),
        &Publication {
            id,
            batch: published.batch,
            due_at: published.due_at,
            setup: &setup,
            checks_key: checks_key.as_str(),
        },
        state.clock.now(),
    )
    .await?;
    Ok(())
}

pub async fn change_settings(
    state: &PluginState,
    ports: &GradingPorts,
    caller: &Caller,
    id: AssignmentId,
    setup: Setup,
) -> Result<AssignmentSummary, Error> {
    let assignment = taught(state, caller, Duty::Release, id).await?;
    let checks_key = kept_checks(ports, id, &setup).await?;
    let changed = store::change_settings(
        state.db.pool(),
        id,
        &setup,
        checks_key.as_str(),
        state.clock.now(),
    )
    .await?;
    if !changed {
        return Err(Error::NoSuchAssignment);
    }
    summary(state, ports, assignment.id).await
}

pub async fn summaries(
    state: &PluginState,
    ports: &GradingPorts,
    caller: &Caller,
) -> Result<Vec<AssignmentSummary>, Error> {
    let taught = store::assignments(state.db.pool())
        .await?
        .into_iter()
        .filter(|assignment| assignment.taught_by(caller, Duty::Review))
        .collect();
    summarise(state, ports, taught).await
}

pub async fn release(
    state: &PluginState,
    ports: &GradingPorts,
    caller: &Caller,
    id: AssignmentId,
) -> Result<AssignmentSummary, Error> {
    let assignment = taught(state, caller, Duty::Release, id).await?;
    let now = state.clock.now();
    if store::release(state.db.pool(), id, caller.user(), now).await? {
        state.publish(&GradesReleased {
            assignment: id.as_uuid(),
            batch: assignment.batch,
            released_by: caller.user(),
        });
    }
    summary(state, ports, id).await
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

pub async fn could_not_grade(state: &PluginState, id: SubmissionId) -> Result<(), Error> {
    let pool = state.db.pool();
    let Some(submission) = store::submission(pool, id).await? else {
        return Ok(());
    };
    let assignment = store::assignment(pool, submission.assignment)
        .await?
        .ok_or(Error::NoSuchAssignment)?;
    let mut transaction = pool.begin().await?;
    store::record_grade(
        &mut transaction,
        id,
        &domain::not_graded(assignment.points_possible),
        None,
        state.clock.now(),
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

pub async fn adjust(
    state: &PluginState,
    ports: &GradingPorts,
    adjustment: Override<'_>,
) -> Result<SubmissionDetail, Error> {
    let reason = Reason::for_score(adjustment.reason)?;
    let submission = reviewed_submission(state, adjustment.reviewer, adjustment.submission).await?;
    let possible = submission.points_possible.ok_or(Error::NotGraded)?;
    store::insert_adjustment(
        state.db.pool(),
        &NewAdjustment {
            submission: submission.id,
            reviewer: adjustment.reviewer.user(),
            points: adjusted_points(adjustment.points, possible)?,
            reason: reason.as_str(),
            request_id: adjustment.request_id,
            at: state.clock.now(),
        },
    )
    .await?;
    detail(state, ports, submission.id).await
}

pub async fn review_sheet(
    state: &PluginState,
    ports: &GradingPorts,
    caller: &Caller,
    id: AssignmentId,
) -> Result<ReviewSheet, Error> {
    let assignment = taught(state, caller, Duty::Review, id).await?;
    let pool = state.db.pool();
    let submissions = store::latest_submissions(pool, id).await?;
    let submitted: HashSet<Uuid> = submissions
        .iter()
        .map(|submission| submission.student.as_uuid())
        .collect();
    let not_submitted = class_list(ports, assignment.batch)
        .await?
        .into_iter()
        .filter(|entry| {
            entry
                .person
                .is_none_or(|person| !submitted.contains(&person.as_uuid()))
        })
        .collect();
    Ok(ReviewSheet {
        summary: summary(state, ports, id).await?,
        submissions,
        not_submitted,
        extensions: extensions::of_assignment(pool, id).await?,
    })
}

pub struct Marks {
    pub assignment: Assignment,
    pub submissions: Vec<Submission>,
}

pub struct Person {
    pub name: String,
    pub email: Option<String>,
}

pub async fn marks(state: &PluginState, caller: &Caller, id: AssignmentId) -> Result<Marks, Error> {
    let assignment = taught(state, caller, Duty::Review, id).await?;
    Ok(Marks {
        submissions: store::latest_submissions(state.db.pool(), id).await?,
        assignment,
    })
}

pub async fn batch_marks(
    state: &PluginState,
    caller: &Caller,
    batch: Uuid,
) -> Result<Vec<Marks>, Error> {
    let pool = state.db.pool();
    let mut labs = Vec::new();
    for assignment in store::assignments(pool).await? {
        if assignment.batch == batch && assignment.taught_by(caller, Duty::Review) {
            labs.push(Marks {
                submissions: store::latest_submissions(pool, assignment.id).await?,
                assignment,
            });
        }
    }
    if labs.is_empty() && !caller.holds_on(Duty::Review.permission(), Scope::Batch(batch)) {
        return Err(Error::NotTeaching(Duty::Review));
    }
    labs.sort_by(|left, right| {
        (left.assignment.due_at, &left.assignment.title)
            .cmp(&(right.assignment.due_at, &right.assignment.title))
    });
    Ok(labs)
}

pub async fn people(state: &PluginState) -> Result<HashMap<UserId, Person>, Error> {
    Ok(studio_auth::service::users(state.db.pool())
        .await?
        .into_iter()
        .map(|user| {
            let person = Person {
                name: user.display_name,
                email: user.email,
            };
            (UserId::from_uuid(user.id.as_uuid()), person)
        })
        .collect())
}

pub async fn reviewed_submission(
    state: &PluginState,
    caller: &Caller,
    id: SubmissionId,
) -> Result<Submission, Error> {
    let submission = store::submission(state.db.pool(), id)
        .await?
        .ok_or(Error::NoSuchSubmission)?;
    taught(state, caller, Duty::Review, submission.assignment).await?;
    Ok(submission)
}

pub async fn detail(
    state: &PluginState,
    ports: &GradingPorts,
    id: SubmissionId,
) -> Result<SubmissionDetail, Error> {
    let pool = state.db.pool();
    let submission = store::submission(pool, id)
        .await?
        .ok_or(Error::NoSuchSubmission)?;
    let checks = store::checks(pool, id).await?;
    Ok(SubmissionDetail {
        feedback: feedback_on(state, ports, &submission, &checks).await?,
        adjustments: store::adjustments(pool, id).await?,
        checks,
        submission,
    })
}

pub async fn executed_notebook(
    ports: &GradingPorts,
    submission: Submission,
) -> Result<Vec<u8>, Error> {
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

pub async fn taught(
    state: &PluginState,
    caller: &Caller,
    duty: Duty,
    id: AssignmentId,
) -> Result<Assignment, Error> {
    let assignment = store::assignment(state.db.pool(), id)
        .await?
        .ok_or(Error::NoSuchAssignment)?;
    if assignment.taught_by(caller, duty) {
        Ok(assignment)
    } else {
        Err(Error::NotTeaching(duty))
    }
}

pub async fn class_list(ports: &GradingPorts, batch: Uuid) -> Result<Vec<RosterEntry>, Error> {
    Ok(ports.roster.students_of(BatchId::from_uuid(batch)).await?)
}

async fn summary(
    state: &PluginState,
    ports: &GradingPorts,
    id: AssignmentId,
) -> Result<AssignmentSummary, Error> {
    let assignment = store::assignment(state.db.pool(), id)
        .await?
        .ok_or(Error::NoSuchAssignment)?;
    summarise(state, ports, vec![assignment])
        .await?
        .pop()
        .ok_or(Error::NoSuchAssignment)
}

async fn summarise(
    state: &PluginState,
    ports: &GradingPorts,
    assignments: Vec<Assignment>,
) -> Result<Vec<AssignmentSummary>, Error> {
    let counts: HashMap<AssignmentId, (u32, u32)> = store::submission_counts(state.db.pool())
        .await?
        .into_iter()
        .map(|counts| (counts.assignment, (counts.students, counts.waiting)))
        .collect();
    let batches: HashSet<Uuid> = assignments
        .iter()
        .map(|assignment| assignment.batch)
        .collect();
    let mut enrolled: HashMap<Uuid, u32> = HashMap::new();
    for batch in batches {
        let students = class_list(ports, batch).await?.len();
        enrolled.insert(batch, u32::try_from(students).unwrap_or(u32::MAX));
    }
    Ok(assignments
        .into_iter()
        .map(|assignment| {
            let (students, waiting) = counts.get(&assignment.id).copied().unwrap_or_default();
            AssignmentSummary {
                enrolled: enrolled.get(&assignment.batch).copied().unwrap_or_default(),
                assignment,
                students,
                waiting,
            }
        })
        .collect())
}

async fn kept_checks(
    ports: &GradingPorts,
    id: AssignmentId,
    setup: &Setup,
) -> Result<BlobKey, Error> {
    let key = BlobKey::new(format!(
        "grading/assignments/{id}/checks/{}.py",
        Uuid::now_v7().simple()
    ))?;
    ports
        .blobs
        .put(&key, setup.checks.as_bytes().to_vec())
        .await?;
    Ok(key)
}

async fn feedback_on(
    state: &PluginState,
    ports: &GradingPorts,
    submission: &Submission,
    checks: &[CheckResult],
) -> Result<Feedback, Error> {
    let first_failing_check = if checks.iter().any(|check| !check.passed) {
        let assignment = store::assignment(state.db.pool(), submission.assignment)
            .await?
            .ok_or(Error::NoSuchAssignment)?;
        let source = ports
            .blobs
            .get(&BlobKey::new(assignment.checks_key)?)
            .await?;
        feedback::first_failing_check(checks, &checks::declared(&String::from_utf8_lossy(&source)))
    } else {
        None
    };
    let crash = match &submission.executed_key {
        Some(key) => feedback::crash(&ports.blobs.get(&BlobKey::new(key.clone())?).await?),
        None => None,
    };
    Ok(Feedback {
        first_failing_check,
        crash,
    })
}
