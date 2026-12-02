use axum::Json;
use axum::extract::{Path, State};
use studio_plugin::{Caller, PluginState, Problem};

use crate::cohort::{CohortId, CohortList, CohortRoster};
use crate::service;

pub(crate) async fn cohorts(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<CohortList>, Problem> {
    Ok(Json(
        service::cohorts_taught_by(state.db.pool(), caller.user()).await?,
    ))
}

pub(crate) async fn cohort(
    State(state): State<PluginState>,
    caller: Caller,
    Path(cohort): Path<CohortId>,
) -> Result<Json<CohortRoster>, Problem> {
    Ok(Json(
        service::taught_cohort_roster(state.db.pool(), cohort, caller.user()).await?,
    ))
}
