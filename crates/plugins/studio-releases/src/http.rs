use std::sync::Arc;

use axum::{Extension, Json};

use crate::ReleasePlan;

pub(crate) async fn status(Extension(plan): Extension<Arc<ReleasePlan>>) -> Json<ReleasePlan> {
    Json(ReleasePlan::clone(&plan))
}
