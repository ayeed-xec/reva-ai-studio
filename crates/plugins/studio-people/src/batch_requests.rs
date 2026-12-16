use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_auth::service as accounts;
use studio_plugin::UserId;
use studio_plugin::events::{Decision, DecisionKind};
use time::OffsetDateTime;
use uuid::Uuid;

use studio_ports::roster::{PersonId, Roster};

use crate::class_lists::ClassLists;
use crate::error::PeopleError;
use crate::requests::InvalidRequest;
use crate::store::{self, BatchRequestRow};

const MAX_NOTE_CHARS: usize = 500;

#[derive(Deserialize)]
pub(crate) struct BatchRequestDraft {
    note: String,
}

#[derive(Deserialize)]
pub(crate) struct BatchRequestDecision {
    added: bool,
}

#[derive(Serialize)]
pub(crate) struct BatchRequestView {
    id: Uuid,
    person_id: Uuid,
    person_name: String,
    email: Option<String>,
    note: String,
    state: String,
    #[serde(with = "time::serde::rfc3339")]
    requested_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct MyBatchRequest {
    request: Option<BatchRequestView>,
}

#[derive(Serialize)]
pub(crate) struct MyBatch {
    pub(crate) in_batch: bool,
    request: Option<BatchRequestView>,
}

#[derive(Serialize)]
pub(crate) struct BatchRequestList {
    requests: Vec<BatchRequestView>,
}

fn note_of(draft: &BatchRequestDraft) -> Result<String, InvalidRequest> {
    let note = draft.note.split_whitespace().collect::<Vec<_>>().join(" ");
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(InvalidRequest::ReasonTooLong);
    }
    Ok(note)
}

async fn views(
    pool: &PgPool,
    rows: Vec<BatchRequestRow>,
) -> Result<Vec<BatchRequestView>, PeopleError> {
    let users: HashMap<Uuid, _> = accounts::users(pool)
        .await?
        .into_iter()
        .map(|user| (user.id.as_uuid(), user))
        .collect();
    Ok(rows
        .into_iter()
        .map(|row| {
            let user = users.get(&row.user_id);
            BatchRequestView {
                id: row.id,
                person_id: row.user_id,
                person_name: user.map_or_else(
                    || "A former member of staff".to_owned(),
                    |user| user.display_name.clone(),
                ),
                email: user.and_then(|user| user.email.clone()),
                note: row.note,
                state: row.state,
                requested_at: row.created_at,
            }
        })
        .collect())
}

pub(crate) async fn submit(
    pool: &PgPool,
    person: UserId,
    draft: BatchRequestDraft,
    now: OffsetDateTime,
) -> Result<MyBatchRequest, PeopleError> {
    let note = note_of(&draft)?;
    store::insert_batch_request(pool, Uuid::now_v7(), person.as_uuid(), &note, now).await?;
    mine(pool, person).await
}

pub(crate) async fn mine(pool: &PgPool, person: UserId) -> Result<MyBatchRequest, PeopleError> {
    let rows: Vec<BatchRequestRow> = store::open_batch_request_of(pool, person.as_uuid())
        .await?
        .into_iter()
        .collect();
    Ok(MyBatchRequest {
        request: views(pool, rows).await?.into_iter().next(),
    })
}

pub(crate) async fn my_batch(pool: &PgPool, person: UserId) -> Result<MyBatch, PeopleError> {
    let batches = ClassLists::new(pool.clone())
        .batches_of(PersonId::from_uuid(person.as_uuid()))
        .await
        .map_err(|error| PeopleError::Database(sqlx::Error::Protocol(error.to_string())))?;
    Ok(MyBatch {
        in_batch: !batches.is_empty(),
        request: mine(pool, person).await?.request,
    })
}

pub(crate) async fn open(pool: &PgPool) -> Result<BatchRequestList, PeopleError> {
    let rows = store::open_batch_requests(pool).await?;
    Ok(BatchRequestList {
        requests: views(pool, rows).await?,
    })
}

pub(crate) async fn decide(
    pool: &PgPool,
    id: Uuid,
    admin: UserId,
    decision: BatchRequestDecision,
    now: OffsetDateTime,
) -> Result<(BatchRequestList, Decision), PeopleError> {
    if !store::close_batch_request(pool, id, admin.as_uuid(), decision.added, now).await? {
        return Err(PeopleError::RequestNotFound);
    }
    let person = store::batch_request_person(pool, id).await?;
    Ok((open(pool).await?, decided(person, id, decision.added)))
}

pub(crate) fn decided(person: Uuid, request: Uuid, added: bool) -> Decision {
    let (kind, what, detail) = if added {
        (
            DecisionKind::BatchJoinAdded,
            "Your request to join a batch was approved and you were added.",
            "Your batch's labs and bookings now show in REVA AI Studio.",
        )
    } else {
        (
            DecisionKind::BatchJoinDeclined,
            "Your request to join a batch was declined.",
            "Talk to your teacher or the AI Lab administrators if you still need to join a batch.",
        )
    };
    Decision {
        recipient: UserId::from_uuid(person),
        kind,
        reference: request.to_string(),
        what: what.to_owned(),
        detail: detail.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_tidied_and_limited() {
        let tidy = note_of(&BatchRequestDraft {
            note: "  I teach   CS301  ".to_owned(),
        });
        assert_eq!(tidy, Ok("I teach CS301".to_owned()));
        let long = note_of(&BatchRequestDraft {
            note: "a".repeat(501),
        });
        assert_eq!(long, Err(InvalidRequest::ReasonTooLong));
    }
}
