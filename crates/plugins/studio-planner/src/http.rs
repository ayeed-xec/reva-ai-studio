use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::{Extension, Json};
use serde::Deserialize;
use studio_plugin::{Caller, PluginState};
use studio_ports::identity::EmailAddress;
use studio_ports::notifier::{Notification, Notifier, Recipient};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::MANAGE;
use crate::contract::{
    ApprovalRule, BlockRequest, CancelRequest, DecideRequest, LabRequest, PersonalRequest,
    PlanPreview, Reservation, Turn,
};
use crate::error::PlannerError;
use crate::service::{self, Actor};
use crate::settings::PlannerSettings;

pub(crate) type Courier = Option<Arc<dyn Notifier>>;

fn actor(caller: &Caller) -> Actor {
    Actor {
        id: caller.user().as_uuid(),
        manager: caller.holds(MANAGE),
    }
}

pub(crate) async fn preview(
    State(state): State<PluginState>,
    caller: Caller,
    Json(request): Json<LabRequest>,
) -> Result<Json<PlanPreview>, PlannerError> {
    let now = state.clock.now();
    service::preview(state.db.pool(), actor(&caller), &request, now)
        .await
        .map(Json)
}

pub(crate) async fn labs(
    State(state): State<PluginState>,
    caller: Caller,
    Json(request): Json<LabRequest>,
) -> Result<Json<PlanPreview>, PlannerError> {
    let now = state.clock.now();
    service::book_lab(state.db.pool(), actor(&caller), &request, now)
        .await
        .map(Json)
}

pub(crate) async fn requests(
    State(state): State<PluginState>,
    caller: Caller,
    Json(request): Json<PersonalRequest>,
) -> Result<Json<Reservation>, PlannerError> {
    let now = state.clock.now();
    service::request(state.db.pool(), actor(&caller), &request, now)
        .await
        .map(Json)
}

pub(crate) async fn blocks(
    State(state): State<PluginState>,
    caller: Caller,
    Json(request): Json<BlockRequest>,
) -> Result<Json<Reservation>, PlannerError> {
    let now = state.clock.now();
    service::block(state.db.pool(), actor(&caller), &request, now)
        .await
        .map(Json)
}

#[derive(Deserialize)]
pub(crate) struct Range {
    #[serde(with = "time::serde::rfc3339")]
    from: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    to: OffsetDateTime,
}

pub(crate) async fn calendar(
    State(state): State<PluginState>,
    Query(range): Query<Range>,
) -> Result<Json<Vec<Reservation>>, PlannerError> {
    service::calendar(state.db.pool(), range.from, range.to)
        .await
        .map(Json)
}

pub(crate) async fn turns(
    State(state): State<PluginState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<Turn>>, PlannerError> {
    service::turns(state.db.pool(), id).await.map(Json)
}

pub(crate) async fn decide(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<DecideRequest>,
) -> Result<Json<Reservation>, PlannerError> {
    let now = state.clock.now();
    service::decide(state.db.pool(), actor(&caller), id, &request, now)
        .await
        .map(Json)
}

pub(crate) async fn cancel(
    State(state): State<PluginState>,
    Extension(courier): Extension<Courier>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<CancelRequest>,
) -> Result<Json<Reservation>, PlannerError> {
    let now = state.clock.now();
    let cancelled =
        service::cancel(state.db.pool(), actor(&caller), id, &request.reason, now).await?;
    if let Some(courier) = courier {
        let reservation = &cancelled.reservation;
        for email in &cancelled.emails {
            let Ok(address) = EmailAddress::new(email.as_str()) else {
                continue;
            };
            let notification = Notification {
                recipient: Recipient::Email(address),
                subject: format!("Cancelled: {}", reservation.title),
                body: format!(
                    "{} on {} is cancelled and its GPU seats are free. Reason: {}",
                    reservation.title, reservation.starts_at, reservation.reason
                ),
            };
            if let Err(error) = courier.send(&notification).await {
                tracing::warn!(%error, "planner could not send a cancellation notice");
            }
        }
    }
    Ok(Json(cancelled.reservation))
}

pub(crate) async fn get_settings(
    State(state): State<PluginState>,
) -> Result<Json<PlannerSettings>, PlannerError> {
    service::settings(state.db.pool()).await.map(Json)
}

pub(crate) async fn put_settings(
    State(state): State<PluginState>,
    caller: Caller,
    Json(settings): Json<PlannerSettings>,
) -> Result<Json<PlannerSettings>, PlannerError> {
    let now = state.clock.now();
    service::save_settings(state.db.pool(), actor(&caller), &settings, now)
        .await
        .map(Json)
}

pub(crate) async fn get_rules(
    State(state): State<PluginState>,
) -> Result<Json<Vec<ApprovalRule>>, PlannerError> {
    service::approval_rules(state.db.pool()).await.map(Json)
}

pub(crate) async fn put_rules(
    State(state): State<PluginState>,
    caller: Caller,
    Json(rules): Json<Vec<ApprovalRule>>,
) -> Result<Json<Vec<ApprovalRule>>, PlannerError> {
    let now = state.clock.now();
    service::save_approval_rules(state.db.pool(), actor(&caller), &rules, now)
        .await
        .map(Json)
}
