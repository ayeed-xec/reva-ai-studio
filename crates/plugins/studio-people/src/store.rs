use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::cohort::{CohortId, NewCohort};
use crate::roster::Enrolment;

pub(crate) struct CohortRow {
    pub id: CohortId,
    pub name: String,
    pub programme: String,
    pub year_of_study: i16,
    pub enrolled: i64,
}

pub(crate) struct Assignment {
    pub cohort_id: CohortId,
    pub faculty_id: Uuid,
}

pub(crate) struct EnrolledIn {
    pub email: String,
    pub cohort: String,
}

pub(crate) struct Teaches {
    pub faculty_id: Uuid,
    pub cohort: String,
}

pub(crate) async fn insert_cohort(
    executor: impl PgExecutor<'_>,
    id: CohortId,
    cohort: &NewCohort,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO people_cohorts (id, name, programme, year_of_study, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5)",
        id.as_uuid(),
        cohort.name,
        cohort.programme,
        cohort.year_of_study,
        now,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn cohorts(executor: impl PgExecutor<'_>) -> Result<Vec<CohortRow>, sqlx::Error> {
    sqlx::query_as!(
        CohortRow,
        r#"SELECT people_cohorts.id AS "id: CohortId", people_cohorts.name,
                  people_cohorts.programme, people_cohorts.year_of_study,
                  (SELECT count(*) FROM people_enrolments
                   WHERE people_enrolments.cohort_id = people_cohorts.id) AS "enrolled!"
           FROM people_cohorts
           ORDER BY people_cohorts.year_of_study, people_cohorts.name"#,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn cohorts_taught_by(
    executor: impl PgExecutor<'_>,
    faculty_id: Uuid,
) -> Result<Vec<CohortRow>, sqlx::Error> {
    sqlx::query_as!(
        CohortRow,
        r#"SELECT people_cohorts.id AS "id: CohortId", people_cohorts.name,
                  people_cohorts.programme, people_cohorts.year_of_study,
                  (SELECT count(*) FROM people_enrolments
                   WHERE people_enrolments.cohort_id = people_cohorts.id) AS "enrolled!"
           FROM people_cohorts
           JOIN people_cohort_faculty ON people_cohort_faculty.cohort_id = people_cohorts.id
           WHERE people_cohort_faculty.faculty_id = $1
           ORDER BY people_cohorts.year_of_study, people_cohorts.name"#,
        faculty_id,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn cohort(
    executor: impl PgExecutor<'_>,
    id: CohortId,
) -> Result<Option<CohortRow>, sqlx::Error> {
    sqlx::query_as!(
        CohortRow,
        r#"SELECT people_cohorts.id AS "id: CohortId", people_cohorts.name,
                  people_cohorts.programme, people_cohorts.year_of_study,
                  (SELECT count(*) FROM people_enrolments
                   WHERE people_enrolments.cohort_id = people_cohorts.id) AS "enrolled!"
           FROM people_cohorts
           WHERE people_cohorts.id = $1"#,
        id.as_uuid(),
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn lock_cohort(
    executor: impl PgExecutor<'_>,
    id: CohortId,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM people_cohorts WHERE id = $1 FOR UPDATE",
        id.as_uuid(),
    )
    .fetch_optional(executor)
    .await
    .map(|found| found.is_some())
}

pub(crate) async fn enrolments(
    executor: impl PgExecutor<'_>,
    cohort_id: CohortId,
) -> Result<Vec<Enrolment>, sqlx::Error> {
    sqlx::query_as!(
        Enrolment,
        "SELECT roll_number, display_name, email FROM people_enrolments
         WHERE cohort_id = $1
         ORDER BY roll_number",
        cohort_id.as_uuid(),
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn insert_enrolment(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    cohort_id: CohortId,
    student: &Enrolment,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO people_enrolments
             (id, cohort_id, roll_number, display_name, email, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $6)",
        id,
        cohort_id.as_uuid(),
        student.roll_number,
        student.display_name,
        student.email,
        now,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn update_enrolment(
    executor: impl PgExecutor<'_>,
    cohort_id: CohortId,
    student: &Enrolment,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE people_enrolments SET display_name = $3, email = $4, updated_at = $5
         WHERE cohort_id = $1 AND roll_number = $2",
        cohort_id.as_uuid(),
        student.roll_number,
        student.display_name,
        student.email,
        now,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn assignments(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<Assignment>, sqlx::Error> {
    sqlx::query_as!(
        Assignment,
        r#"SELECT cohort_id AS "cohort_id: CohortId", faculty_id FROM people_cohort_faculty
           ORDER BY created_at, faculty_id"#,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn assign_faculty(
    executor: impl PgExecutor<'_>,
    cohort_id: CohortId,
    faculty_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO people_cohort_faculty (cohort_id, faculty_id, created_at, updated_at)
         VALUES ($1, $2, $3, $3)
         ON CONFLICT (cohort_id, faculty_id) DO NOTHING",
        cohort_id.as_uuid(),
        faculty_id,
        now,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn unassign_faculty(
    executor: impl PgExecutor<'_>,
    cohort_id: CohortId,
    faculty_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM people_cohort_faculty WHERE cohort_id = $1 AND faculty_id = $2",
        cohort_id.as_uuid(),
        faculty_id,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn teaches(
    executor: impl PgExecutor<'_>,
    cohort_id: CohortId,
    faculty_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM people_cohort_faculty WHERE cohort_id = $1 AND faculty_id = $2
           ) AS "teaches!""#,
        cohort_id.as_uuid(),
        faculty_id,
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn enrolled_cohort_names(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<EnrolledIn>, sqlx::Error> {
    sqlx::query_as!(
        EnrolledIn,
        "SELECT people_enrolments.email, people_cohorts.name AS cohort
         FROM people_enrolments
         JOIN people_cohorts ON people_cohorts.id = people_enrolments.cohort_id
         ORDER BY people_cohorts.year_of_study, people_cohorts.name",
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn taught_cohort_names(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<Teaches>, sqlx::Error> {
    sqlx::query_as!(
        Teaches,
        "SELECT people_cohort_faculty.faculty_id, people_cohorts.name AS cohort
         FROM people_cohort_faculty
         JOIN people_cohorts ON people_cohorts.id = people_cohort_faculty.cohort_id
         ORDER BY people_cohorts.year_of_study, people_cohorts.name",
    )
    .fetch_all(executor)
    .await
}
