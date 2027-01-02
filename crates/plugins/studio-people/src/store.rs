use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::cohort::{CohortId, NewCohort};
use crate::grants::OpenGrant;
use crate::requests::{Approval, NewRequest};
use crate::roster::Enrolment;

pub(crate) struct CohortRow {
    pub id: CohortId,
    pub name: String,
    pub programme: Option<String>,
    pub year_of_study: i16,
    pub enrolled: i64,
}

pub(crate) struct EnrolledIn {
    pub email: String,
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

pub(crate) async fn delete_enrolment(
    executor: impl PgExecutor<'_>,
    cohort_id: CohortId,
    roll_number: &str,
) -> Result<Option<(String, String)>, sqlx::Error> {
    sqlx::query_as(
        "DELETE FROM people_enrolments WHERE cohort_id = $1 AND roll_number = $2
         RETURNING display_name, email",
    )
    .bind(cohort_id.as_uuid())
    .bind(roll_number)
    .fetch_optional(executor)
    .await
}

pub(crate) async fn cohorts_enrolling(
    executor: impl PgExecutor<'_>,
    email: &str,
) -> Result<Vec<CohortId>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT people_cohorts.id AS "id: CohortId"
           FROM people_cohorts
           JOIN people_enrolments ON people_enrolments.cohort_id = people_cohorts.id
           WHERE people_enrolments.email = $1
           ORDER BY people_cohorts.created_at, people_cohorts.id"#,
        email,
    )
    .fetch_all(executor)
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

pub(crate) struct RequestRow {
    pub id: Uuid,
    pub student_id: Uuid,
    pub requested_minutes: i32,
    pub slice_gb: i16,
    pub reason: String,
    pub status: String,
    pub endorsed_by: Option<Uuid>,
    pub endorsed_at: Option<OffsetDateTime>,
    pub decided_at: Option<OffsetDateTime>,
    pub granted_minutes: Option<i32>,
    pub expires_at: Option<OffsetDateTime>,
    pub decision_note: Option<String>,
    pub created_at: OffsetDateTime,
}

#[derive(Clone, Copy)]
pub(crate) struct Totals {
    pub granted: i64,
    pub used: i64,
    pub next_expiry: Option<OffsetDateTime>,
}

pub(crate) async fn insert_request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    student: Uuid,
    request: &NewRequest,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO people_compute_requests
             (id, student_id, requested_minutes, slice_gb, reason, status, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, 'pending', $6, $6)",
        id,
        student,
        request.minutes,
        request.slice_gb,
        request.reason,
        now,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn find_request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<RequestRow>, sqlx::Error> {
    sqlx::query_as!(
        RequestRow,
        "SELECT id, student_id, requested_minutes, slice_gb, reason, status, endorsed_by,
                endorsed_at, decided_at, granted_minutes, expires_at, decision_note, created_at
         FROM people_compute_requests
         WHERE id = $1",
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn requests_of_student(
    executor: impl PgExecutor<'_>,
    student: Uuid,
) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as!(
        RequestRow,
        "SELECT id, student_id, requested_minutes, slice_gb, reason, status, endorsed_by,
                endorsed_at, decided_at, granted_minutes, expires_at, decision_note, created_at
         FROM people_compute_requests
         WHERE student_id = $1
         ORDER BY created_at DESC, id DESC",
        student,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn open_requests(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as!(
        RequestRow,
        "SELECT id, student_id, requested_minutes, slice_gb, reason, status, endorsed_by,
                endorsed_at, decided_at, granted_minutes, expires_at, decision_note, created_at
         FROM people_compute_requests
         WHERE status IN ('pending', 'endorsed')
         ORDER BY created_at, id",
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn recently_decided_requests(
    executor: impl PgExecutor<'_>,
    limit: i64,
) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as!(
        RequestRow,
        "SELECT id, student_id, requested_minutes, slice_gb, reason, status, endorsed_by,
                endorsed_at, decided_at, granted_minutes, expires_at, decision_note, created_at
         FROM people_compute_requests
         WHERE status IN ('approved', 'declined')
         ORDER BY decided_at DESC, id DESC
         LIMIT $1",
        limit,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn endorse_request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    faculty: Uuid,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "UPDATE people_compute_requests
         SET status = 'endorsed', endorsed_by = $2, endorsed_at = $3, updated_at = $3
         WHERE id = $1 AND status = 'pending'",
        id,
        faculty,
        now,
    )
    .execute(executor)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn approve_request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    admin: Uuid,
    approval: &Approval,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "UPDATE people_compute_requests
         SET status = 'approved', decided_by = $2, decided_at = $3, updated_at = $3,
             granted_minutes = $4, expires_at = $5, decision_note = $6
         WHERE id = $1 AND status IN ('pending', 'endorsed') AND student_id <> $2",
        id,
        admin,
        now,
        approval.minutes,
        approval.expires_at,
        approval.note,
    )
    .execute(executor)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn decline_request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    admin: Uuid,
    note: Option<&str>,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "UPDATE people_compute_requests
         SET status = 'declined', decided_by = $2, decided_at = $3, updated_at = $3,
             decision_note = $4
         WHERE id = $1 AND status IN ('pending', 'endorsed') AND student_id <> $2",
        id,
        admin,
        now,
        note,
    )
    .execute(executor)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn compute_totals(
    executor: impl PgExecutor<'_>,
    student: Uuid,
    now: OffsetDateTime,
) -> Result<Totals, sqlx::Error> {
    sqlx::query_as!(
        Totals,
        r#"SELECT
               COALESCE((SELECT sum(granted_minutes) FROM people_compute_requests
                         WHERE student_id = $1 AND status = 'approved' AND expires_at > $2), 0)
                   AS "granted!",
               COALESCE((SELECT sum(parts.minutes)
                           FROM people_compute_charge_parts parts
                           JOIN people_compute_requests requests ON requests.id = parts.request_id
                          WHERE requests.student_id = $1 AND requests.status = 'approved'
                            AND requests.expires_at > $2), 0) AS "used!",
               (SELECT min(expires_at) FROM people_compute_requests
                WHERE student_id = $1 AND status = 'approved' AND expires_at > $2) AS next_expiry"#,
        student,
        now,
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn insert_charge(
    executor: impl PgExecutor<'_>,
    booking: Uuid,
    student: Uuid,
    minutes: i32,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "INSERT INTO people_compute_charges (booking_id, student_id, minutes, created_at)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (booking_id) DO NOTHING",
        booking,
        student,
        minutes,
        now,
    )
    .execute(executor)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn lock_grants(
    executor: impl PgExecutor<'_>,
    student: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "SELECT id FROM people_compute_requests
          WHERE student_id = $1 AND status = 'approved' AND expires_at > $2
          ORDER BY id
            FOR UPDATE",
        student,
        now,
    )
    .fetch_all(executor)
    .await
    .map(drop)
}

pub(crate) async fn open_grants(
    executor: impl PgExecutor<'_>,
    student: Uuid,
    now: OffsetDateTime,
) -> Result<Vec<OpenGrant>, sqlx::Error> {
    sqlx::query_as!(
        OpenGrant,
        r#"SELECT requests.id,
                  (COALESCE(requests.granted_minutes, 0) - COALESCE(
                      (SELECT sum(parts.minutes) FROM people_compute_charge_parts parts
                        WHERE parts.request_id = requests.id), 0))::integer AS "free!"
             FROM people_compute_requests requests
            WHERE requests.student_id = $1 AND requests.status = 'approved'
              AND requests.expires_at > $2
            ORDER BY requests.expires_at, requests.id"#,
        student,
        now,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn insert_charge_part(
    executor: impl PgExecutor<'_>,
    booking: Uuid,
    request: Uuid,
    minutes: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO people_compute_charge_parts (booking_id, request_id, minutes)
         VALUES ($1, $2, $3)",
        booking,
        request,
        minutes,
    )
    .execute(executor)
    .await
    .map(drop)
}

#[derive(sqlx::FromRow)]
pub(crate) struct BatchRequestRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub note: String,
    pub state: String,
    pub created_at: OffsetDateTime,
}

const BATCH_REQUEST_COLUMNS: &str = "id, user_id, note, state::text AS state, created_at";

pub(crate) async fn insert_batch_request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    user: Uuid,
    note: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO people_batch_requests (id, user_id, note, created_at)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (user_id) WHERE state = 'pending' DO NOTHING",
    )
    .bind(id)
    .bind(user)
    .bind(note)
    .bind(now)
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn open_batch_request_of(
    executor: impl PgExecutor<'_>,
    user: Uuid,
) -> Result<Option<BatchRequestRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {BATCH_REQUEST_COLUMNS} FROM people_batch_requests
         WHERE user_id = $1 AND state = 'pending'"
    ))
    .bind(user)
    .fetch_optional(executor)
    .await
}

pub(crate) async fn open_batch_requests(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<BatchRequestRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {BATCH_REQUEST_COLUMNS} FROM people_batch_requests
         WHERE state = 'pending' ORDER BY created_at"
    ))
    .fetch_all(executor)
    .await
}

pub(crate) async fn close_batch_request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    admin: Uuid,
    added: bool,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE people_batch_requests
         SET state = (CASE WHEN $3 THEN 'added' ELSE 'declined' END)::people_batch_request_state,
             decided_by = $2, decided_at = $4
         WHERE id = $1 AND state = 'pending'",
    )
    .bind(id)
    .bind(admin)
    .bind(added)
    .bind(now)
    .execute(executor)
    .await
    .map(|done| done.rows_affected() == 1)
}

type StaffRow = (Option<String>, Option<String>, Option<String>);

pub(crate) async fn staff_details(
    executor: impl PgExecutor<'_>,
    user: Uuid,
) -> Result<Option<StaffRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT employee_id, department, phone FROM people_staff_details WHERE user_id = $1",
    )
    .bind(user)
    .fetch_optional(executor)
    .await
}

pub(crate) async fn staff_details_for_update(
    connection: &mut sqlx::PgConnection,
    user: Uuid,
) -> Result<Option<StaffRow>, sqlx::Error> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('people_staff_details:' || $1::text, 0))",
    )
    .bind(user)
    .execute(&mut *connection)
    .await?;
    sqlx::query_as(
        "SELECT employee_id, department, phone FROM people_staff_details WHERE user_id = $1 FOR UPDATE",
    )
    .bind(user)
    .fetch_optional(&mut *connection)
    .await
}

pub(crate) async fn save_staff_details(
    executor: impl PgExecutor<'_>,
    user: Uuid,
    by: Uuid,
    [employee_id, department, phone]: [&Option<String>; 3],
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO people_staff_details (user_id, employee_id, department, phone, updated_at, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (user_id) DO UPDATE SET employee_id = EXCLUDED.employee_id,
             department = EXCLUDED.department, phone = EXCLUDED.phone,
             updated_at = EXCLUDED.updated_at, updated_by = EXCLUDED.updated_by",
    )
    .bind(user)
    .bind(employee_id)
    .bind(department)
    .bind(phone)
    .bind(now)
    .bind(by)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn batch_request_person(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar("SELECT user_id FROM people_batch_requests WHERE id = $1")
        .bind(id)
        .fetch_one(executor)
        .await
}
