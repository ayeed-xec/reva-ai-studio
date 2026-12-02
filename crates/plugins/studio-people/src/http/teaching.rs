use axum::Json;
use axum::extract::State;
use studio_plugin::{Caller, PluginState, Problem};

use crate::VIEW_ROSTER;
use crate::cohort::CohortList;
use crate::service;

pub(crate) async fn cohorts(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<CohortList>, Problem> {
    Ok(Json(
        service::cohorts_within(
            state.db.pool(),
            caller.reach(VIEW_ROSTER),
            state.clock.now(),
        )
        .await?,
    ))
}
