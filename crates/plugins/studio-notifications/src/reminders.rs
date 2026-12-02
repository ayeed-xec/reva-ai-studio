use std::collections::BTreeMap;

use studio_db::jobs::{JobId, NewJob};
use studio_plugin::events::NotificationRequested;
use studio_plugin::events::teaching::{GradesReleased, LabPublished};
use studio_plugin::{Job, PluginState, UserId};
use studio_ports::roster::{BatchId, Roster};
use time::{Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::error::NotificationsError;
use crate::jobs::{Remind, Reminder};
use crate::{service, store};

const DUE_SOON_LEAD: Duration = Duration::hours(24);
const BATCH_NAME: &str = "your class";
const UNKNOWN_LAB: &str = "your lab";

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
    roster: &dyn Roster,
    job: Remind,
) -> Result<(), NotificationsError> {
    let now = state.clock.now();
    let saved = store::due_soon(state.db.pool(), job.assignment).await?;
    let lab = saved
        .as_ref()
        .map_or_else(|| UNKNOWN_LAB.to_owned(), |row| row.title.clone());
    let (topic, time) = match job.reminder {
        Reminder::NewLab => match &saved {
            Some(row) => ("teaching.new_lab", row.due_at),
            None => return Ok(()),
        },
        Reminder::DueSoon { due_at } => match &saved {
            Some(row) if row.due_at.unix_timestamp() == due_at && now < row.due_at => {
                ("teaching.due_soon", row.due_at)
            }
            _ => return Ok(()),
        },
        Reminder::GradesReleased => ("teaching.grades_released", now),
    };
    let facts = BTreeMap::from([
        ("lab", lab),
        ("batch", BATCH_NAME.to_owned()),
        ("time", clock_text(time)),
    ]);
    let students = roster
        .students_of(BatchId::from_uuid(job.batch))
        .await?
        .into_iter()
        .filter_map(|entry| entry.person);
    for person in students {
        service::request_delivery(
            state,
            NotificationRequested {
                recipient: UserId::from_uuid(person.as_uuid()),
                topic,
                reference: reference(job.assignment),
                facts: facts.clone(),
            },
        )
        .await?;
    }
    Ok(())
}

fn reference(assignment: Uuid) -> String {
    assignment.to_string()
}

fn clock_text(moment: OffsetDateTime) -> String {
    let moment = moment.to_offset(UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        moment.year(),
        u8::from(moment.month()),
        moment.day(),
        moment.hour(),
        moment.minute()
    )
}
