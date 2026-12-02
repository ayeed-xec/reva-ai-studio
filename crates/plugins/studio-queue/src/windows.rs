use std::collections::HashMap;

use serde::Deserialize;
use studio_plugin::{Caller, PluginState};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{self, WindowState};
use crate::error::QueueError;
use crate::service::{Experiments, column_integer};
use crate::store::{self, NewWindow};
use crate::view::WindowDecisionRow;

const MAX_REASON_CHARS: usize = 500;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WindowRequest {
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    ends_at: OffsetDateTime,
    gpu_shares: u32,
    reason: String,
}

pub(crate) async fn request_window(
    state: &PluginState,
    desk: &Experiments,
    caller: &Caller,
    request: WindowRequest,
) -> Result<Uuid, QueueError> {
    let reason = request.reason.trim();
    if reason.is_empty() || reason.chars().count() > MAX_REASON_CHARS {
        return Err(QueueError::Invalid(format!(
            "Say in up to {MAX_REASON_CHARS} characters what the window is for, such as training a 7B model on four GPU shares."
        )));
    }
    let now = state.clock.now();
    domain::check_window(
        request.starts_at,
        request.ends_at,
        request.gpu_shares,
        desk.settings.pool_shares,
        now,
        desk.settings.offset,
    )?;
    let id = Uuid::now_v7();
    store::insert_window(
        state.db.pool(),
        &NewWindow {
            id,
            requester: caller.user().as_uuid(),
            starts_at: request.starts_at,
            ends_at: request.ends_at,
            gpu_shares: column_integer(request.gpu_shares)?,
            reason,
            created_at: now,
        },
    )
    .await?;
    Ok(id)
}

pub(crate) async fn window_requests(
    state: &PluginState,
) -> Result<Vec<WindowDecisionRow>, QueueError> {
    let pool = state.db.pool();
    let names: HashMap<Uuid, String> = studio_auth::service::users(pool)
        .await?
        .into_iter()
        .map(|user| (user.id.as_uuid(), user.display_name))
        .collect();
    Ok(store::requested_windows(pool, state.clock.now())
        .await?
        .into_iter()
        .map(|window| WindowDecisionRow::new(&names, window))
        .collect())
}

pub(crate) async fn decide_window(
    state: &PluginState,
    caller: &Caller,
    id: Uuid,
    decision: WindowState,
) -> Result<(), QueueError> {
    let decided = store::decide_window(
        state.db.pool(),
        id,
        decision,
        caller.user().as_uuid(),
        state.clock.now(),
    )
    .await?;
    if decided {
        Ok(())
    } else {
        Err(QueueError::WrongState(
            "This request has already been decided or does not exist. Reload the list.",
        ))
    }
}
