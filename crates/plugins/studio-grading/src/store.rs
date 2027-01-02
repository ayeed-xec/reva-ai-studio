use std::num::NonZeroU32;

use sqlx::{PgExecutor, PgTransaction};
use studio_db::DbError;
use studio_plugin::UserId;
use studio_ports::grading::{CheckResult, TimeLimit};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{AssignmentId, Grade, LabId, Setup, SubmissionId, SubmissionState};

pub struct Assignment {
    pub id: AssignmentId,
    pub lab: LabId,
    pub batch: Uuid,
    pub due_at: OffsetDateTime,
    pub title: String,
    pub checks_key: String,
    pub time_limit: TimeLimit,
    pub points_possible: NonZeroU32,
    pub released_at: Option<OffsetDateTime>,
}

pub struct Submission {
    pub id: SubmissionId,
    pub assignment: AssignmentId,
    pub student: UserId,
    pub notebook_key: String,
    pub state: SubmissionState,
    pub points_earned: Option<u32>,
    pub points_possible: Option<NonZeroU32>,
    pub adjusted_points: Option<u32>,
    pub executed_key: Option<String>,
    pub detail: Option<String>,
    pub late: bool,
    pub submitted_at: OffsetDateTime,
    pub graded_at: Option<OffsetDateTime>,
}

pub struct Adjustment {
    pub reviewer: UserId,
    pub points: u32,
    pub reason: String,
    pub at: OffsetDateTime,
}

pub struct SubmissionCounts {
    pub assignment: AssignmentId,
    pub students: u32,
    pub waiting: u32,
}

pub struct ProgressRow {
    pub assignment: Uuid,
    pub student: Uuid,
    pub submitted: bool,
    pub graded: bool,
    pub extended_to: Option<OffsetDateTime>,
}

pub struct NewSubmission<'a> {
    pub id: SubmissionId,
    pub assignment: AssignmentId,
    pub student: UserId,
    pub notebook_key: &'a str,
    pub late: bool,
    pub at: OffsetDateTime,
}

pub struct Publication<'a> {
    pub id: AssignmentId,
    pub batch: Uuid,
    pub due_at: OffsetDateTime,
    pub setup: &'a Setup,
    pub checks_key: &'a str,
}

pub struct NewAdjustment<'a> {
    pub submission: SubmissionId,
    pub reviewer: UserId,
    pub points: u32,
    pub reason: &'a str,
    pub request_id: &'a str,
    pub at: OffsetDateTime,
}

struct AssignmentRow {
    id: AssignmentId,
    lab: LabId,
    cohort_id: Uuid,
    due_at: OffsetDateTime,
    title: String,
    checks_key: String,
    time_limit_seconds: i32,
    points_possible: i32,
    released_at: Option<OffsetDateTime>,
}

struct SubmissionRow {
    id: SubmissionId,
    assignment: AssignmentId,
    student_id: Uuid,
    notebook_key: String,
    state: SubmissionState,
    points_earned: Option<i32>,
    points_possible: Option<i32>,
    adjusted_points: Option<i32>,
    executed_key: Option<String>,
    detail: Option<String>,
    late: bool,
    submitted_at: OffsetDateTime,
    graded_at: Option<OffsetDateTime>,
}

pub async fn save_publication(
    executor: impl PgExecutor<'_>,
    publication: &Publication<'_>,
    at: OffsetDateTime,
) -> Result<(), DbError> {
    let setup = publication.setup;
    sqlx::query!(
        "INSERT INTO grading_assignments
             (assignment_id, lab_id, cohort_id, due_at, title, checks_key, time_limit_seconds,
              points_possible, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)
         ON CONFLICT (assignment_id) DO UPDATE SET title = $5, due_at = $4, updated_at = $9",
        publication.id as AssignmentId,
        setup.lab as LabId,
        publication.batch,
        publication.due_at,
        setup.title.as_str(),
        publication.checks_key,
        to_column(setup.time_limit.seconds(), "time_limit_seconds")?,
        to_column(setup.points_possible.get(), "points_possible")?,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn replace_checks(
    executor: impl PgExecutor<'_>,
    id: AssignmentId,
    setup: &Setup,
    checks_key: &str,
    at: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE grading_assignments SET checks_key = $2, points_possible = $3, updated_at = $4
         WHERE assignment_id = $1",
    )
    .bind(id)
    .bind(checks_key)
    .bind(to_column(setup.points_possible.get(), "points_possible")?)
    .bind(at)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn change_settings(
    executor: impl PgExecutor<'_>,
    id: AssignmentId,
    setup: &Setup,
    checks_key: &str,
    at: OffsetDateTime,
) -> Result<bool, DbError> {
    let changed = sqlx::query!(
        "UPDATE grading_assignments
         SET title = $3, checks_key = $4, time_limit_seconds = $5, points_possible = $6, updated_at = $7
         WHERE assignment_id = $1 AND lab_id = $2",
        id as AssignmentId,
        setup.lab as LabId,
        setup.title.as_str(),
        checks_key,
        to_column(setup.time_limit.seconds(), "time_limit_seconds")?,
        to_column(setup.points_possible.get(), "points_possible")?,
        at,
    )
    .execute(executor)
    .await?
    .rows_affected();
    Ok(changed == 1)
}

pub async fn assignment(
    executor: impl PgExecutor<'_>,
    id: AssignmentId,
) -> Result<Option<Assignment>, DbError> {
    sqlx::query_as!(
        AssignmentRow,
        r#"SELECT assignment_id AS "id: AssignmentId", lab_id AS "lab: LabId", cohort_id, due_at, title,
                  checks_key, time_limit_seconds, points_possible, released_at
           FROM grading_assignments WHERE assignment_id = $1"#,
        id as AssignmentId,
    )
    .fetch_optional(executor)
    .await?
    .map(Assignment::try_from)
    .transpose()
}

pub async fn assignments(executor: impl PgExecutor<'_>) -> Result<Vec<Assignment>, DbError> {
    sqlx::query_as!(
        AssignmentRow,
        r#"SELECT assignment_id AS "id: AssignmentId", lab_id AS "lab: LabId", cohort_id, due_at, title,
                  checks_key, time_limit_seconds, points_possible, released_at
           FROM grading_assignments ORDER BY created_at DESC, title"#,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(Assignment::try_from)
    .collect()
}

pub async fn visible_assignments(
    executor: impl PgExecutor<'_>,
    student: UserId,
    batches: &[Uuid],
) -> Result<Vec<Assignment>, DbError> {
    sqlx::query_as!(
        AssignmentRow,
        r#"SELECT a.assignment_id AS "id: AssignmentId", a.lab_id AS "lab: LabId", a.cohort_id, a.due_at,
                  a.title, a.checks_key, a.time_limit_seconds, a.points_possible, a.released_at
           FROM grading_assignments a
           WHERE a.cohort_id = ANY($2)
              OR EXISTS (SELECT 1 FROM grading_submissions s
                         WHERE s.assignment_id = a.assignment_id AND s.student_id = $1)
           ORDER BY a.due_at, a.title"#,
        student.as_uuid(),
        batches,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(Assignment::try_from)
    .collect()
}

pub async fn submission_counts(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<SubmissionCounts>, DbError> {
    let rows = sqlx::query!(
        r#"SELECT assignment_id AS "assignment: AssignmentId",
                  count(DISTINCT student_id) AS "students!",
                  count(*) FILTER (WHERE state = 'queued') AS "waiting!"
           FROM grading_submissions GROUP BY assignment_id"#,
    )
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SubmissionCounts {
                assignment: row.assignment,
                students: from_count(row.students, "students")?,
                waiting: from_count(row.waiting, "waiting")?,
            })
        })
        .collect()
}

pub async fn progress(
    executor: impl PgExecutor<'_>,
    assignments: &[Uuid],
) -> Result<Vec<ProgressRow>, DbError> {
    Ok(sqlx::query_as!(
        ProgressRow,
        r#"SELECT people.assignment_id AS "assignment!", people.student_id AS "student!",
                  EXISTS (SELECT 1 FROM grading_submissions s
                          WHERE s.assignment_id = people.assignment_id
                            AND s.student_id = people.student_id) AS "submitted!",
                  EXISTS (SELECT 1 FROM grading_submissions s
                          JOIN grading_assignments a ON a.assignment_id = s.assignment_id
                          WHERE s.assignment_id = people.assignment_id
                            AND s.student_id = people.student_id
                            AND s.state <> 'queued'
                            AND a.released_at IS NOT NULL) AS "graded!",
                  e.due_at AS "extended_to?"
           FROM (SELECT assignment_id, student_id FROM grading_submissions
                 WHERE assignment_id = ANY($1)
                 UNION
                 SELECT assignment_id, student_id FROM grading_extensions
                 WHERE assignment_id = ANY($1)) people
           LEFT JOIN grading_extensions e
                  ON e.assignment_id = people.assignment_id AND e.student_id = people.student_id"#,
        assignments,
    )
    .fetch_all(executor)
    .await?)
}

pub async fn release(
    executor: impl PgExecutor<'_>,
    id: AssignmentId,
    by: UserId,
    at: OffsetDateTime,
) -> Result<bool, DbError> {
    let released = sqlx::query!(
        "UPDATE grading_assignments SET released_at = $3, released_by = $2, updated_at = $3
         WHERE assignment_id = $1 AND released_at IS NULL",
        id as AssignmentId,
        by.as_uuid(),
        at,
    )
    .execute(executor)
    .await?
    .rows_affected();
    Ok(released == 1)
}

pub async fn insert_submission(
    executor: impl PgExecutor<'_>,
    submission: &NewSubmission<'_>,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO grading_submissions
             (id, assignment_id, student_id, notebook_key, state, late, created_at, updated_at)
         VALUES ($1, $2, $3, $4, 'queued', $5, $6, $6)",
        submission.id as SubmissionId,
        submission.assignment as AssignmentId,
        submission.student.as_uuid(),
        submission.notebook_key,
        submission.late,
        submission.at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn submission(
    executor: impl PgExecutor<'_>,
    id: SubmissionId,
) -> Result<Option<Submission>, DbError> {
    sqlx::query_as!(
        SubmissionRow,
        r#"SELECT s.id AS "id: SubmissionId", s.assignment_id AS "assignment: AssignmentId", s.student_id,
                  s.notebook_key, s.state AS "state: SubmissionState", s.points_earned, s.points_possible,
                  (SELECT o.points FROM grading_overrides o WHERE o.submission_id = s.id
                   ORDER BY o.created_at DESC, o.id DESC LIMIT 1) AS adjusted_points,
                  s.executed_key, s.detail, s.late, s.created_at AS submitted_at, s.graded_at
           FROM grading_submissions s WHERE s.id = $1"#,
        id as SubmissionId,
    )
    .fetch_optional(executor)
    .await?
    .map(Submission::try_from)
    .transpose()
}

pub async fn latest_submissions(
    executor: impl PgExecutor<'_>,
    assignment: AssignmentId,
) -> Result<Vec<Submission>, DbError> {
    sqlx::query_as!(
        SubmissionRow,
        r#"SELECT DISTINCT ON (s.student_id)
                  s.id AS "id: SubmissionId", s.assignment_id AS "assignment: AssignmentId", s.student_id,
                  s.notebook_key, s.state AS "state: SubmissionState", s.points_earned, s.points_possible,
                  (SELECT o.points FROM grading_overrides o WHERE o.submission_id = s.id
                   ORDER BY o.created_at DESC, o.id DESC LIMIT 1) AS adjusted_points,
                  s.executed_key, s.detail, s.late, s.created_at AS submitted_at, s.graded_at
           FROM grading_submissions s WHERE s.assignment_id = $1
           ORDER BY s.student_id, s.created_at DESC, s.id DESC"#,
        assignment as AssignmentId,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(Submission::try_from)
    .collect()
}

pub async fn student_submissions(
    executor: impl PgExecutor<'_>,
    student: UserId,
) -> Result<Vec<Submission>, DbError> {
    sqlx::query_as!(
        SubmissionRow,
        r#"SELECT s.id AS "id: SubmissionId", s.assignment_id AS "assignment: AssignmentId", s.student_id,
                  s.notebook_key, s.state AS "state: SubmissionState", s.points_earned, s.points_possible,
                  (SELECT o.points FROM grading_overrides o WHERE o.submission_id = s.id
                   ORDER BY o.created_at DESC, o.id DESC LIMIT 1) AS adjusted_points,
                  s.executed_key, s.detail, s.late, s.created_at AS submitted_at, s.graded_at
           FROM grading_submissions s WHERE s.student_id = $1
           ORDER BY s.created_at DESC, s.id DESC"#,
        student.as_uuid(),
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(Submission::try_from)
    .collect()
}

pub async fn record_grade(
    transaction: &mut PgTransaction<'_>,
    id: SubmissionId,
    grade: &Grade,
    executed_key: Option<&str>,
    at: OffsetDateTime,
) -> Result<bool, DbError> {
    let recorded = sqlx::query!(
        "UPDATE grading_submissions
         SET state = $2, points_earned = $3, points_possible = $4, executed_key = $5, detail = $6,
             graded_at = $7, updated_at = $7
         WHERE id = $1 AND state = 'queued'",
        id as SubmissionId,
        grade.state as SubmissionState,
        to_column(grade.earned, "points_earned")?,
        to_column(grade.possible.get(), "points_possible")?,
        executed_key,
        grade.detail.as_deref(),
        at,
    )
    .execute(&mut **transaction)
    .await?
    .rows_affected()
        == 1;
    if recorded {
        insert_checks(transaction, id, &grade.checks, at).await?;
    }
    Ok(recorded)
}

async fn insert_checks(
    transaction: &mut PgTransaction<'_>,
    id: SubmissionId,
    checks: &[CheckResult],
    at: OffsetDateTime,
) -> Result<(), DbError> {
    let positions = (0..checks.len())
        .map(|position| to_column(position, "position"))
        .collect::<Result<Vec<_>, _>>()?;
    let points = checks
        .iter()
        .map(|check| to_column(check.points, "points"))
        .collect::<Result<Vec<_>, _>>()?;
    let names: Vec<String> = checks.iter().map(|check| check.name.clone()).collect();
    let passed: Vec<bool> = checks.iter().map(|check| check.passed).collect();
    let messages: Vec<String> = checks.iter().map(|check| check.message.clone()).collect();
    sqlx::query!(
        "INSERT INTO grading_checks (submission_id, position, name, points, passed, message, created_at, updated_at)
         SELECT $1, checked.position, checked.name, checked.points, checked.passed, checked.message, $7, $7
         FROM unnest($2::integer[], $3::text[], $4::integer[], $5::boolean[], $6::text[])
             AS checked (position, name, points, passed, message)",
        id as SubmissionId,
        &positions,
        &names,
        &points,
        &passed,
        &messages,
        at,
    )
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn checks(
    executor: impl PgExecutor<'_>,
    id: SubmissionId,
) -> Result<Vec<CheckResult>, DbError> {
    let rows = sqlx::query!(
        "SELECT name, points, passed, message FROM grading_checks WHERE submission_id = $1 ORDER BY position",
        id as SubmissionId,
    )
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(CheckResult {
                name: row.name,
                points: from_column(row.points, "points")?,
                passed: row.passed,
                message: row.message,
            })
        })
        .collect()
}

pub async fn insert_adjustment(
    executor: impl PgExecutor<'_>,
    adjustment: &NewAdjustment<'_>,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO grading_overrides (id, submission_id, reviewer_id, points, reason, request_id, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
        Uuid::now_v7(),
        adjustment.submission as SubmissionId,
        adjustment.reviewer.as_uuid(),
        to_column(adjustment.points, "points")?,
        adjustment.reason,
        adjustment.request_id,
        adjustment.at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn adjustments(
    executor: impl PgExecutor<'_>,
    id: SubmissionId,
) -> Result<Vec<Adjustment>, DbError> {
    let rows = sqlx::query!(
        "SELECT reviewer_id, points, reason, created_at FROM grading_overrides
         WHERE submission_id = $1 ORDER BY created_at, id",
        id as SubmissionId,
    )
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(Adjustment {
                reviewer: UserId::from_uuid(row.reviewer_id),
                points: from_column(row.points, "points")?,
                reason: row.reason,
                at: row.created_at,
            })
        })
        .collect()
}

impl TryFrom<AssignmentRow> for Assignment {
    type Error = DbError;

    fn try_from(row: AssignmentRow) -> Result<Self, DbError> {
        let seconds = from_column(row.time_limit_seconds, "time_limit_seconds")?;
        Ok(Self {
            id: row.id,
            lab: row.lab,
            batch: row.cohort_id,
            due_at: row.due_at,
            title: row.title,
            checks_key: row.checks_key,
            time_limit: TimeLimit::from_seconds(seconds).map_err(|_| DbError::OutOfRange {
                column: "time_limit_seconds",
            })?,
            points_possible: positive(row.points_possible, "points_possible")?,
            released_at: row.released_at,
        })
    }
}

impl TryFrom<SubmissionRow> for Submission {
    type Error = DbError;

    fn try_from(row: SubmissionRow) -> Result<Self, DbError> {
        Ok(Self {
            id: row.id,
            assignment: row.assignment,
            student: UserId::from_uuid(row.student_id),
            notebook_key: row.notebook_key,
            state: row.state,
            points_earned: row
                .points_earned
                .map(|points| from_column(points, "points_earned"))
                .transpose()?,
            points_possible: row
                .points_possible
                .map(|points| positive(points, "points_possible"))
                .transpose()?,
            adjusted_points: row
                .adjusted_points
                .map(|points| from_column(points, "points"))
                .transpose()?,
            executed_key: row.executed_key,
            detail: row.detail,
            late: row.late,
            submitted_at: row.submitted_at,
            graded_at: row.graded_at,
        })
    }
}

fn to_column<T: TryInto<i32>>(value: T, column: &'static str) -> Result<i32, DbError> {
    value.try_into().map_err(|_| DbError::OutOfRange { column })
}

fn from_column(value: i32, column: &'static str) -> Result<u32, DbError> {
    u32::try_from(value).map_err(|_| DbError::OutOfRange { column })
}

fn from_count(value: i64, column: &'static str) -> Result<u32, DbError> {
    u32::try_from(value).map_err(|_| DbError::OutOfRange { column })
}

fn positive(value: i32, column: &'static str) -> Result<NonZeroU32, DbError> {
    NonZeroU32::new(from_column(value, column)?).ok_or(DbError::OutOfRange { column })
}
