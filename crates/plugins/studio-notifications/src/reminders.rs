use std::collections::{BTreeMap, HashMap};

use studio_db::jobs::{JobId, NewJob};
use studio_plugin::events::teaching::{GradesReleased, LabPublished};
use studio_plugin::events::{Decision, DecisionKind, NotificationRequested};
use studio_plugin::{Job, PluginState, UserId};
use studio_ports::roster::{BatchId, PersonId, Roster};
use studio_ports::submissions::{StudentProgress, Submissions};
use time::{Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::error::NotificationsError;
use crate::jobs::{Remind, Reminder};
use crate::store::DueSoonRow;
use crate::{service, store};

const DUE_SOON_LEAD: Duration = Duration::hours(24);
const UNNAMED_BATCH: &str = "your batch";
const UNKNOWN_LAB: &str = "your lab";

pub(crate) struct Classes<'a> {
    pub roster: &'a dyn Roster,
    pub submissions: &'a dyn Submissions,
}

pub(crate) async fn lab_published(
    state: &PluginState,
    published: LabPublished,
) -> Result<(), NotificationsError> {
    let now = state.clock.now();
    store::save_due_soon(
        state.db.pool(),
        published.assignment,
        published.batch,
        &published.title,
        published.due_at,
        now,
    )
    .await?;
    let new_lab = Remind {
        assignment: published.assignment,
        batch: published.batch,
        reminder: Reminder::NewLab,
        student: None,
    };
    enqueue(
        state,
        &new_lab,
        format!("new_lab:{}", published.assignment),
        now,
    )
    .await?;
    let due_at = published.due_at.unix_timestamp();
    let due_soon = Remind {
        reminder: Reminder::DueSoon { due_at },
        ..new_lab
    };
    enqueue(
        state,
        &due_soon,
        format!("due_soon:{}:{due_at}", published.assignment),
        (published.due_at - DUE_SOON_LEAD).max(now),
    )
    .await
}

pub(crate) async fn grades_released(
    state: &PluginState,
    released: GradesReleased,
) -> Result<(), NotificationsError> {
    let job = Remind {
        assignment: released.assignment,
        batch: released.batch,
        reminder: Reminder::GradesReleased,
        student: None,
    };
    enqueue(
        state,
        &job,
        format!("grades_released:{}", released.assignment),
        state.clock.now(),
    )
    .await
}

async fn enqueue(
    state: &PluginState,
    job: &Remind,
    key: String,
    run_at: OffsetDateTime,
) -> Result<(), NotificationsError> {
    let payload = serde_json::to_value(job)?;
    studio_db::store::enqueue_job(
        state.db.pool(),
        &NewJob {
            id: JobId::generate(),
            kind: Remind::KIND,
            idempotency_key: &key,
            payload: &payload,
            max_attempts: Remind::MAX_ATTEMPTS,
            run_at,
        },
    )
    .await?;
    Ok(())
}

pub(crate) async fn send(
    state: &PluginState,
    classes: &Classes<'_>,
    job: Remind,
) -> Result<(), NotificationsError> {
    let now = state.clock.now();
    let saved = store::due_soon(state.db.pool(), job.assignment).await?;
    let lab = saved
        .as_ref()
        .map_or_else(|| UNKNOWN_LAB.to_owned(), |row| row.title.clone());
    let (topic, recipients) = match (job.reminder, &saved) {
        (Reminder::NewLab, Some(row)) => (
            "teaching.new_lab",
            at_one_time(students(classes.roster, job.batch).await?, row.due_at),
        ),
        (Reminder::DueSoon { due_at }, Some(row)) => (
            "teaching.due_soon",
            due_soon(state, classes, &job, row, due_at).await?,
        ),
        (Reminder::GradesReleased, _) => (
            DecisionKind::GradesReleased.topic(),
            at_one_time(students(classes.roster, job.batch).await?, now),
        ),
        (Reminder::NewLab | Reminder::DueSoon { .. }, None) => return Ok(()),
    };
    let batch = BatchId::from_uuid(job.batch);
    let batch_name = classes
        .roster
        .batch_names(&[batch])
        .await?
        .remove(&batch)
        .unwrap_or_else(|| UNNAMED_BATCH.to_owned());
    for (person, time) in recipients {
        let recipient = UserId::from_uuid(person.as_uuid());
        let offset = service::preferences(state, recipient).await?.utc_offset;
        let time = clock_text(time, offset);
        let request = if matches!(job.reminder, Reminder::GradesReleased) {
            Decision {
                recipient,
                kind: DecisionKind::GradesReleased,
                reference: job.assignment.to_string(),
                what: lab.clone(),
                detail: format!("Grades for the lab {lab} were released to your batch on {time}."),
            }
            .notice()
        } else {
            NotificationRequested {
                recipient,
                topic,
                reference: job.assignment.to_string(),
                facts: BTreeMap::from([
                    ("lab", lab.clone()),
                    ("batch", batch_name.clone()),
                    ("time", time),
                ]),
            }
        };
        service::request_delivery(state, request).await?;
    }
    Ok(())
}

async fn students(roster: &dyn Roster, batch: Uuid) -> Result<Vec<PersonId>, NotificationsError> {
    Ok(roster
        .students_of(BatchId::from_uuid(batch))
        .await?
        .into_iter()
        .filter_map(|entry| entry.person)
        .collect())
}

fn at_one_time(people: Vec<PersonId>, time: OffsetDateTime) -> Vec<(PersonId, OffsetDateTime)> {
    people.into_iter().map(|person| (person, time)).collect()
}

async fn due_soon(
    state: &PluginState,
    classes: &Classes<'_>,
    job: &Remind,
    row: &DueSoonRow,
    due_at: i64,
) -> Result<Vec<(PersonId, OffsetDateTime)>, NotificationsError> {
    let now = state.clock.now();
    let progress: HashMap<PersonId, StudentProgress> = classes
        .submissions
        .progress(&[job.assignment])
        .await?
        .into_iter()
        .map(|progress| (progress.person, progress))
        .collect();
    if let Some(student) = job.student {
        let person = PersonId::from_uuid(student);
        return Ok(progress
            .get(&person)
            .filter(|progress| !progress.stage.has_submitted())
            .and_then(|progress| progress.extended_to)
            .filter(|own| own.unix_timestamp() == due_at && now < *own)
            .map(|own| vec![(person, own)])
            .unwrap_or_default());
    }
    if row.due_at.unix_timestamp() != due_at || now >= row.due_at {
        return Ok(Vec::new());
    }
    let mut recipients = Vec::new();
    for person in students(classes.roster, job.batch).await? {
        let standing = progress.get(&person);
        if standing.is_some_and(|progress| progress.stage.has_submitted()) {
            continue;
        }
        match standing.and_then(|progress| progress.extended_to) {
            Some(own) if own != row.due_at => remind_later(state, job, person, own).await?,
            _ => recipients.push((person, row.due_at)),
        }
    }
    Ok(recipients)
}

async fn remind_later(
    state: &PluginState,
    job: &Remind,
    person: PersonId,
    own: OffsetDateTime,
) -> Result<(), NotificationsError> {
    let due_at = own.unix_timestamp();
    let later = Remind {
        assignment: job.assignment,
        batch: job.batch,
        reminder: Reminder::DueSoon { due_at },
        student: Some(person.as_uuid()),
    };
    enqueue(
        state,
        &later,
        format!("due_soon:{}:{}:{due_at}", job.assignment, person.as_uuid()),
        (own - DUE_SOON_LEAD).max(state.clock.now()),
    )
    .await
}

fn clock_text(moment: OffsetDateTime, offset: UtcOffset) -> String {
    let local = moment.to_offset(offset);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} {}",
        local.year(),
        u8::from(local.month()),
        local.day(),
        local.hour(),
        local.minute(),
        zone(offset)
    )
}

fn zone(offset: UtcOffset) -> String {
    if offset.is_utc() {
        return "UTC".to_owned();
    }
    let minutes = offset.whole_minutes();
    let sign = if minutes < 0 { '-' } else { '+' };
    let minutes = minutes.unsigned_abs();
    format!("UTC{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn writes_the_time_in_the_reader_time_zone() -> Result<(), time::error::ComponentRange> {
        let moment = datetime!(2026-12-04 09:00 UTC);

        assert_eq!(clock_text(moment, UtcOffset::UTC), "2026-12-04 09:00 UTC");
        assert_eq!(
            clock_text(moment, UtcOffset::from_hms(5, 30, 0)?),
            "2026-12-04 14:30 UTC+05:30"
        );
        assert_eq!(
            clock_text(moment, UtcOffset::from_hms(-10, 0, 0)?),
            "2026-12-03 23:00 UTC-10:00"
        );
        Ok(())
    }
}
