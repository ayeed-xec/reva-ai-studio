use std::collections::{BTreeMap, HashMap};

use sqlx::PgPool;
use sqlx::error::DatabaseError;
use studio_auth::service as accounts;
use studio_auth::user::UserSummary;
use studio_plugin::events::NotificationRequested;
use studio_plugin::{Reach, Scope, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::PeopleError;
use crate::grants::balance;
use crate::requests::{
    APPROVED, ApprovalDraft, DECLINED, DeclineDraft, ENDORSED, MyGrants, NewRequest, PENDING,
    RequestDraft, RequestView,
};
use crate::store;
use crate::store::RequestRow;

const RECENT_DECISIONS: i64 = 30;
const MINUTES_PER_HOUR: u32 = 60;
const TOPIC: &str = "people.request_decided";

struct Directory {
    users: HashMap<Uuid, UserSummary>,
    batch_names: HashMap<Uuid, String>,
}

struct Listed {
    view: RequestView,
    batches: Vec<Uuid>,
}

impl Directory {
    async fn load(pool: &PgPool) -> Result<Self, PeopleError> {
        Ok(Self {
            users: accounts::users(pool)
                .await?
                .into_iter()
                .map(|user| (user.id.as_uuid(), user))
                .collect(),
            batch_names: store::cohorts(pool)
                .await?
                .into_iter()
                .map(|row| (row.id.as_uuid(), row.name))
                .collect(),
        })
    }

    async fn list(&self, pool: &PgPool, row: RequestRow) -> Result<Listed, PeopleError> {
        let student = self.users.get(&row.student_id);
        let batches: Vec<Uuid> = match student.and_then(|user| user.email.as_deref()) {
            Some(email) => store::cohorts_enrolling(pool, &email.to_lowercase())
                .await?
                .into_iter()
                .map(crate::cohort::CohortId::as_uuid)
                .collect(),
            None => Vec::new(),
        };
        let name_of = |id: &Uuid| self.users.get(id).map(|user| user.display_name.clone());
        Ok(Listed {
            batches: batches.clone(),
            view: RequestView {
                id: row.id,
                student_id: row.student_id,
                student_name: student.map_or_else(
                    || "A former student".to_owned(),
                    |user| user.display_name.clone(),
                ),
                batch: batches
                    .first()
                    .and_then(|batch| self.batch_names.get(batch).cloned()),
                needs_support: !batches.is_empty(),
                hours: row.requested_minutes.unsigned_abs() / MINUTES_PER_HOUR,
                slice_gb: row.slice_gb.unsigned_abs(),
                reason: row.reason,
                status: row.status,
                requested_at: row.created_at,
                endorsed_by: row.endorsed_by.as_ref().and_then(name_of),
                endorsed_at: row.endorsed_at,
                granted_hours: row
                    .granted_minutes
                    .map(|minutes| minutes.unsigned_abs() / MINUTES_PER_HOUR),
                expires_at: row.expires_at,
                decided_at: row.decided_at,
                decision_note: row.decision_note,
            },
        })
    }

    async fn lists(
        &self,
        pool: &PgPool,
        rows: Vec<RequestRow>,
    ) -> Result<Vec<Listed>, PeopleError> {
        let mut listed = Vec::with_capacity(rows.len());
        for row in rows {
            listed.push(self.list(pool, row).await?);
        }
        Ok(listed)
    }
}

pub(crate) async fn submit(
    pool: &PgPool,
    student: UserId,
    draft: RequestDraft,
    now: OffsetDateTime,
) -> Result<RequestView, PeopleError> {
    let request = NewRequest::try_from(draft)?;
    let id = Uuid::now_v7();
    store::insert_request(pool, id, student.as_uuid(), &request, now)
        .await
        .map_err(|error| {
            if error
                .as_database_error()
                .is_some_and(DatabaseError::is_unique_violation)
            {
                PeopleError::RequestAlreadyOpen
            } else {
                PeopleError::Database(error)
            }
        })?;
    one(pool, id).await
}

pub(crate) async fn mine(
    pool: &PgPool,
    student: UserId,
    now: OffsetDateTime,
) -> Result<MyGrants, PeopleError> {
    let directory = Directory::load(pool).await?;
    let rows = store::requests_of_student(pool, student.as_uuid()).await?;
    Ok(MyGrants {
        balance: balance(store::compute_totals(pool, student.as_uuid(), now).await?),
        requests: directory
            .lists(pool, rows)
            .await?
            .into_iter()
            .map(|listed| listed.view)
            .collect(),
    })
}

pub(crate) async fn endorsements(
    pool: &PgPool,
    reach: Option<&Reach>,
) -> Result<Vec<RequestView>, PeopleError> {
    let directory = Directory::load(pool).await?;
    let rows = store::open_requests(pool).await?;
    Ok(directory
        .lists(pool, rows)
        .await?
        .into_iter()
        .filter(|listed| teaches(reach, &listed.batches))
        .map(|listed| listed.view)
        .collect())
}

pub(crate) async fn endorse(
    pool: &PgPool,
    id: Uuid,
    faculty: UserId,
    reach: Option<&Reach>,
    now: OffsetDateTime,
) -> Result<RequestView, PeopleError> {
    let directory = Directory::load(pool).await?;
    let row = store::find_request(pool, id)
        .await?
        .ok_or(PeopleError::RequestNotFound)?;
    let listed = directory.list(pool, row).await?;
    if !teaches(reach, &listed.batches) {
        return Err(PeopleError::NotYourStudent(listed.view.student_name));
    }
    if !store::endorse_request(pool, id, faculty.as_uuid(), now).await? {
        let current = one(pool, id).await?;
        return if current.status == ENDORSED {
            Ok(current)
        } else {
            Err(PeopleError::RequestAlreadyDecided(current.status))
        };
    }
    one(pool, id).await
}

pub(crate) async fn approvals(pool: &PgPool) -> Result<Vec<RequestView>, PeopleError> {
    let directory = Directory::load(pool).await?;
    let mut rows = store::open_requests(pool).await?;
    rows.extend(store::recently_decided_requests(pool, RECENT_DECISIONS).await?);
    Ok(directory
        .lists(pool, rows)
        .await?
        .into_iter()
        .map(|listed| listed.view)
        .collect())
}

pub(crate) async fn approve(
    pool: &PgPool,
    id: Uuid,
    admin: UserId,
    draft: ApprovalDraft,
    now: OffsetDateTime,
) -> Result<RequestView, PeopleError> {
    let approval = draft.check(now)?;
    if !store::approve_request(pool, id, admin.as_uuid(), &approval, now).await? {
        return Err(refusal(pool, id, admin).await);
    }
    one(pool, id).await
}

pub(crate) async fn decline(
    pool: &PgPool,
    id: Uuid,
    admin: UserId,
    draft: DeclineDraft,
    now: OffsetDateTime,
) -> Result<RequestView, PeopleError> {
    let note = draft.check()?;
    if !store::decline_request(pool, id, admin.as_uuid(), note.as_deref(), now).await? {
        return Err(refusal(pool, id, admin).await);
    }
    one(pool, id).await
}

pub(crate) fn notice(decided: &RequestView) -> Option<NotificationRequested> {
    let (decision, detail) = match (decided.status.as_str(), decided.expires_at) {
        (APPROVED, Some(expires)) => (
            "approved",
            format!(
                "You now have {} more hours, to use before {}. Book a GPU to use them.{}",
                decided.granted_hours.unwrap_or_default(),
                plain_date(expires),
                note_text(decided.decision_note.as_deref()),
            ),
        ),
        (DECLINED, _) => (
            "declined",
            format!(
                "{}{}",
                if decided.needs_support {
                    "Talk to your teacher or the AI Lab administrators if you still need GPU time."
                } else {
                    "Talk to the AI Lab administrators if you still need GPU time."
                },
                note_text(decided.decision_note.as_deref()),
            ),
        ),
        _ => return None,
    };
    Some(NotificationRequested {
        recipient: UserId::from_uuid(decided.student_id),
        topic: TOPIC,
        reference: decided.id.to_string(),
        facts: BTreeMap::from([
            ("decision", decision.to_owned()),
            (
                "time",
                plain_date(decided.decided_at.unwrap_or(decided.requested_at)),
            ),
            ("detail", detail),
        ]),
    })
}

fn note_text(note: Option<&str>) -> String {
    note.map_or_else(String::new, |text| {
        format!(" Note from the administrators: {text}")
    })
}

fn plain_date(moment: OffsetDateTime) -> String {
    format!("{} {} {}", moment.day(), moment.month(), moment.year())
}

fn teaches(reach: Option<&Reach>, batches: &[Uuid]) -> bool {
    reach.is_some_and(|reach| {
        batches
            .iter()
            .any(|batch| reach.covers(Scope::Batch(*batch)))
    })
}

async fn one(pool: &PgPool, id: Uuid) -> Result<RequestView, PeopleError> {
    let row = store::find_request(pool, id)
        .await?
        .ok_or(PeopleError::RequestNotFound)?;
    Ok(Directory::load(pool).await?.list(pool, row).await?.view)
}

async fn refusal(pool: &PgPool, id: Uuid, admin: UserId) -> PeopleError {
    match store::find_request(pool, id).await {
        Ok(Some(row)) if row.status != PENDING && row.status != ENDORSED => {
            PeopleError::RequestAlreadyDecided(row.status)
        }
        Ok(Some(row)) if row.student_id == admin.as_uuid() => PeopleError::OwnRequest,
        Ok(Some(_) | None) => PeopleError::RequestNotFound,
        Err(error) => PeopleError::Database(error),
    }
}
