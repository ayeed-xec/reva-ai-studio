use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_db::DbError;
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::events::{Decision, DecisionKind};
use studio_plugin::{Job, JobHandler, PluginState, UserId, studio_date_time};
use time::{Duration, OffsetDateTime};

use crate::directory::Directory;
use crate::error::PlannerError;
use crate::seats::Step;
use crate::seats::store::{self, Moved};

#[derive(Serialize, Deserialize)]
pub struct AdvanceSeats {}

impl Job for AdvanceSeats {
    const KIND: &'static str = "planner.advance_seats";
}

pub fn handler(directory: Arc<dyn Directory>) -> JobHandler {
    JobHandler::new(move |_: AdvanceSeats, state: PluginState| {
        let directory = Arc::clone(&directory);
        async move { run(&state, directory.as_ref()).await }
    })
}

async fn run(state: &PluginState, directory: &dyn Directory) -> Result<(), PlannerError> {
    let now = state.clock.now();
    let pool = state.db.pool();
    if store::any_live(pool, now).await? {
        keep_ticking(pool, next_minute(now)).await?;
    }
    let moved = store::tick(pool, directory, now).await?;
    for change in once_per_student(&moved) {
        tell(state, change);
    }
    Ok(())
}

pub fn once_per_student(moved: &[Moved]) -> Vec<&Moved> {
    let mut seen = Vec::new();
    let mut told = Vec::new();
    for change in moved {
        let key = (change.user, change.step, change.starts_at);
        if !seen.contains(&key) {
            seen.push(key);
            told.push(change);
        }
    }
    told
}

fn tell(state: &PluginState, change: &Moved) {
    let Some(user) = change.user else {
        return;
    };
    let (kind, what, detail) = match change.step {
        Step::Notify => (
            DecisionKind::TurnSoon,
            "Your GPU turn starts soon",
            format!(
                "Your GPU turn starts at {}. Save your work: the same notebook switches to GPU with your files kept and variables cleared.",
                studio_date_time(change.starts_at)
            ),
        ),
        Step::Miss => (
            DecisionKind::SeatGivenAway,
            "Your GPU seat went to another student",
            "You did not join your GPU turn in time. Keep working on CPU, or ask for a spare seat from your notebook.".to_owned(),
        ),
        _ => return,
    };
    state.publish(
        &Decision {
            recipient: UserId::from_uuid(user),
            kind,
            reference: change.turn.to_string(),
            what: what.to_owned(),
            detail,
        }
        .notice(),
    );
}

pub fn next_minute(now: OffsetDateTime) -> OffsetDateTime {
    now.replace_second(0)
        .and_then(|at| at.replace_nanosecond(0))
        .unwrap_or(now)
        .saturating_add(Duration::MINUTE)
}

pub async fn keep_ticking(pool: &PgPool, at: OffsetDateTime) -> Result<(), PlannerError> {
    let payload = serde_json::to_value(AdvanceSeats {})
        .map_err(|error| PlannerError::Invalid(error.to_string()))?;
    let key = format!("seats-{}", at.unix_timestamp());
    match studio_db::store::enqueue_job(
        pool,
        &NewJob {
            id: JobId::generate(),
            kind: AdvanceSeats::KIND,
            idempotency_key: &key,
            payload: &payload,
            max_attempts: AdvanceSeats::MAX_ATTEMPTS,
            run_at: at,
        },
    )
    .await
    {
        Ok(_) | Err(DbError::EnqueueRace { .. }) => Ok::<(), PlannerError>(()),
        Err(error) => Err(error.into()),
    }?;
    crate::attendance_jobs::keep_marking(pool, crate::attendance_jobs::next_slot(at)).await
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::once_per_student;
    use crate::seats::Step;
    use crate::seats::store::Moved;

    #[test]
    fn a_two_slot_turn_gets_one_notice() {
        let (student, other) = (Some(Uuid::new_v4()), Some(Uuid::new_v4()));
        let at = OffsetDateTime::UNIX_EPOCH;
        let change = |user, step| Moved {
            turn: Uuid::new_v4(),
            user,
            step,
            starts_at: at,
        };
        let moved = [
            change(student, Step::Notify),
            change(student, Step::Notify),
            change(other, Step::Notify),
            change(student, Step::Miss),
        ];
        let told: Vec<_> = once_per_student(&moved)
            .into_iter()
            .map(|change| (change.user, change.step))
            .collect();
        assert_eq!(
            told,
            [
                (student, Step::Notify),
                (other, Step::Notify),
                (student, Step::Miss)
            ]
        );
    }
}
