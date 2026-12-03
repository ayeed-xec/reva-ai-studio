use std::collections::BTreeMap;

use serde::Deserialize;
use studio_plugin::{Caller, PluginState, Scope};
use studio_ports::roster::BatchId;
use time::Duration;
use uuid::Uuid;

use crate::OPEN_LAB_WINDOW;
use crate::class::service::pool;
use crate::class::store::{self, WindowRow};
use crate::class::view::LabWindowView;
use crate::error::FinetuneError;
use crate::service::{Trainer, within};

const SHORTEST_MINUTES: u32 = 15;
const LONGEST_MINUTES: u32 = 240;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WindowRequest {
    pub(crate) batch_id: Uuid,
    pub(crate) minutes: u32,
}

pub(crate) async fn open(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
    request: WindowRequest,
) -> Result<Uuid, FinetuneError> {
    pool(trainer)?;
    if !(SHORTEST_MINUTES..=LONGEST_MINUTES).contains(&request.minutes) {
        return Err(FinetuneError::Invalid(format!(
            "Open the lab window for {SHORTEST_MINUTES} to {LONGEST_MINUTES} minutes."
        )));
    }
    if !caller.holds_on(OPEN_LAB_WINDOW, Scope::Batch(request.batch_id)) {
        return Err(FinetuneError::NotYourBatch);
    }
    let now = state.clock.now();
    let window = WindowRow {
        id: Uuid::now_v7(),
        batch_id: request.batch_id,
        opened_by: caller.user().as_uuid(),
        starts_at: now,
        ends_at: now + Duration::minutes(i64::from(request.minutes)),
    };
    store::insert_window(state.db.pool(), &window).await?;
    Ok(window.id)
}

pub(crate) async fn list(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
) -> Result<Vec<LabWindowView>, FinetuneError> {
    pool(trainer)?;
    let reach = caller.reach(OPEN_LAB_WINDOW);
    let rows: Vec<WindowRow> = store::windows_ending_after(state.db.pool(), state.clock.now())
        .await?
        .into_iter()
        .filter(|window| reach.is_some_and(|reach| reach.covers(Scope::Batch(window.batch_id))))
        .collect();
    named(trainer, rows).await
}

pub(crate) async fn close(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
    id: Uuid,
) -> Result<(), FinetuneError> {
    pool(trainer)?;
    let db = state.db.pool();
    let window = store::window(db, id)
        .await?
        .ok_or(FinetuneError::WindowNotFound)?;
    if !caller.holds_on(OPEN_LAB_WINDOW, Scope::Batch(window.batch_id)) {
        return Err(FinetuneError::NotYourBatch);
    }
    if store::close_window(db, id, state.clock.now()).await? {
        Ok(())
    } else {
        Err(FinetuneError::WindowEnded)
    }
}

pub(crate) async fn open_now(
    state: &PluginState,
    trainer: &Trainer,
    batches: &[BatchId],
) -> Result<Vec<LabWindowView>, FinetuneError> {
    let now = state.clock.now();
    let rows = store::windows_ending_after(state.db.pool(), now)
        .await?
        .into_iter()
        .filter(|window| {
            window.starts_at <= now
                && batches
                    .iter()
                    .any(|batch| batch.as_uuid() == window.batch_id)
        })
        .collect();
    named(trainer, rows).await
}

async fn named(
    trainer: &Trainer,
    rows: Vec<WindowRow>,
) -> Result<Vec<LabWindowView>, FinetuneError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let batches: Vec<BatchId> = rows
        .iter()
        .map(|window| BatchId::from_uuid(window.batch_id))
        .collect();
    let names: BTreeMap<BatchId, String> = within(trainer.roster.batch_names(&batches)).await?;
    Ok(rows
        .into_iter()
        .map(|window| LabWindowView {
            id: window.id,
            batch_id: window.batch_id,
            batch: names
                .get(&BatchId::from_uuid(window.batch_id))
                .cloned()
                .unwrap_or_else(|| "A batch".to_owned()),
            starts_at: window.starts_at,
            ends_at: window.ends_at,
        })
        .collect())
}
