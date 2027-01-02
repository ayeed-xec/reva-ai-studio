use std::collections::HashMap;

use studio_plugin::events::NotebookSubmitted;
use studio_plugin::{PluginState, UserId};
use studio_ports::blobs::BlobKey;
use studio_ports::roster::{BatchId, PersonId};
use uuid::Uuid;

use crate::GradingPorts;
use crate::domain::{AssignmentId, SubmissionId, SubmissionState, cleared_notebook};
use crate::error::Error;
use crate::extensions::store::{self as extensions, Extension};
use crate::jobs;
use crate::service::{SubmissionDetail, detail};
use crate::store::{self, Assignment, NewSubmission, Submission};

pub struct StudentAssignment {
    pub assignment: Assignment,
    pub extension: Option<Extension>,
    pub submissions: Vec<Submission>,
    pub released_result: Option<SubmissionDetail>,
}

pub async fn submit(
    state: &PluginState,
    ports: &GradingPorts,
    id: AssignmentId,
    student: UserId,
    notebook: Vec<u8>,
) -> Result<SubmissionId, Error> {
    let assignment = visible(state, ports, student, id).await?;
    if !batches_of(ports, student)
        .await?
        .contains(&assignment.batch)
    {
        return Err(Error::NoSuchAssignment);
    }
    cleared_notebook(&notebook)?;
    let due_at = extension_of(state, student, id)
        .await?
        .map_or(assignment.due_at, |extension| extension.due_at);
    let submission = SubmissionId::generate();
    let notebook_key = BlobKey::new(format!("grading/submissions/{submission}/submitted.ipynb"))?;
    ports.blobs.put(&notebook_key, notebook).await?;
    let now = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    store::insert_submission(
        &mut *transaction,
        &NewSubmission {
            id: submission,
            assignment: id,
            student,
            notebook_key: notebook_key.as_str(),
            late: now > due_at,
            at: now,
        },
    )
    .await?;
    jobs::enqueue(&mut transaction, submission, now).await?;
    transaction.commit().await?;
    state.publish(&NotebookSubmitted {
        student,
        lab: assignment.lab.as_uuid(),
        notebook_key: notebook_key.as_str().to_owned(),
    });
    Ok(submission)
}

pub async fn student_assignments(
    state: &PluginState,
    ports: &GradingPorts,
    student: UserId,
) -> Result<Vec<(Assignment, Option<Submission>, Option<Extension>)>, Error> {
    let pool = state.db.pool();
    let mut latest: HashMap<AssignmentId, Submission> = HashMap::new();
    for submission in store::student_submissions(pool, student).await? {
        latest.entry(submission.assignment).or_insert(submission);
    }
    let mut extensions: HashMap<AssignmentId, Extension> = extensions::of_student(pool, student)
        .await?
        .into_iter()
        .map(|extension| (extension.assignment, extension))
        .collect();
    Ok(visible_to(state, ports, student)
        .await?
        .into_iter()
        .map(|assignment| {
            let submission = latest.remove(&assignment.id);
            let extension = extensions.remove(&assignment.id);
            (assignment, submission, extension)
        })
        .collect())
}

pub async fn student_assignment(
    state: &PluginState,
    ports: &GradingPorts,
    student: UserId,
    id: AssignmentId,
) -> Result<StudentAssignment, Error> {
    let assignment = visible(state, ports, student, id).await?;
    let submissions: Vec<Submission> = store::student_submissions(state.db.pool(), student)
        .await?
        .into_iter()
        .filter(|submission| submission.assignment == id)
        .collect();
    let released_result = match submissions.first() {
        Some(latest)
            if assignment.released_at.is_some() && latest.state != SubmissionState::Queued =>
        {
            Some(detail(state, ports, latest.id).await?)
        }
        _ => None,
    };
    Ok(StudentAssignment {
        extension: extension_of(state, student, id).await?,
        assignment,
        submissions,
        released_result,
    })
}

pub async fn own_submission(
    state: &PluginState,
    student: UserId,
    id: SubmissionId,
) -> Result<Submission, Error> {
    store::submission(state.db.pool(), id)
        .await?
        .filter(|submission| submission.student == student)
        .ok_or(Error::NoSuchSubmission)
}

async fn visible(
    state: &PluginState,
    ports: &GradingPorts,
    student: UserId,
    id: AssignmentId,
) -> Result<Assignment, Error> {
    visible_to(state, ports, student)
        .await?
        .into_iter()
        .find(|assignment| assignment.id == id)
        .ok_or(Error::NoSuchAssignment)
}

async fn visible_to(
    state: &PluginState,
    ports: &GradingPorts,
    student: UserId,
) -> Result<Vec<Assignment>, Error> {
    let batches = batches_of(ports, student).await?;
    Ok(store::visible_assignments(state.db.pool(), student, &batches).await?)
}

async fn extension_of(
    state: &PluginState,
    student: UserId,
    id: AssignmentId,
) -> Result<Option<Extension>, Error> {
    Ok(extensions::of_student(state.db.pool(), student)
        .await?
        .into_iter()
        .find(|extension| extension.assignment == id))
}

async fn batches_of(ports: &GradingPorts, student: UserId) -> Result<Vec<Uuid>, Error> {
    Ok(ports
        .roster
        .batches_of(PersonId::from_uuid(student.as_uuid()))
        .await?
        .into_iter()
        .map(BatchId::as_uuid)
        .collect())
}
