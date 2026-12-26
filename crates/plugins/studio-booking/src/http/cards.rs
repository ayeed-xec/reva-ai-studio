use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::cards::{self, CardView, HoldView, Wants};
use crate::desk::Desk;
use crate::domain::cards::Choice;
use crate::domain::names::BookingId;

#[derive(Deserialize)]
pub struct Window {
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    ends_at: OffsetDateTime,
}

#[derive(Deserialize)]
pub struct CardRequest {
    size_gb: u16,
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    ends_at: OffsetDateTime,
}

#[derive(Deserialize)]
pub struct LabRequest {
    students: u32,
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    ends_at: OffsetDateTime,
}

#[derive(Serialize)]
pub struct Menu {
    sizes: Vec<Choice>,
}

pub async fn menu(
    State(state): State<PluginState>,
    Extension(desk): Extension<Arc<Desk>>,
    Query(window): Query<Window>,
) -> Result<Json<Menu>, Problem> {
    let now = state.clock.now();
    let slot = cards::slot(&desk, window.starts_at, window.ends_at, now)?;
    Ok(Json(Menu {
        sizes: cards::menu(&desk, state.db.pool(), slot, now).await?,
    }))
}

pub async fn mine(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<Vec<HoldView>>, Problem> {
    Ok(Json(
        cards::mine(state.db.pool(), caller.user(), state.clock.now()).await?,
    ))
}

pub async fn book(
    State(state): State<PluginState>,
    Extension(desk): Extension<Arc<Desk>>,
    caller: Caller,
    Json(request): Json<CardRequest>,
) -> Result<(StatusCode, Json<HoldView>), Problem> {
    let now = state.clock.now();
    let size = cards::size(request.size_gb)?;
    let slot = cards::slot(&desk, request.starts_at, request.ends_at, now)?;
    let hold = cards::book(
        &desk,
        state.db.pool(),
        caller.user(),
        Wants::Size(size),
        slot,
        now,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(hold)))
}

pub async fn book_lab(
    State(state): State<PluginState>,
    Extension(desk): Extension<Arc<Desk>>,
    caller: Caller,
    Json(request): Json<LabRequest>,
) -> Result<(StatusCode, Json<HoldView>), Problem> {
    let now = state.clock.now();
    let slot = cards::slot(&desk, request.starts_at, request.ends_at, now)?;
    let wants = Wants::Lab {
        students: request.students.max(1),
    };
    let hold = cards::book(&desk, state.db.pool(), caller.user(), wants, slot, now).await?;
    Ok((StatusCode::CREATED, Json(hold)))
}

pub async fn release(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    cards::release(
        state.db.pool(),
        caller.user(),
        BookingId::from_uuid(id),
        state.clock.now(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn states(
    State(state): State<PluginState>,
    Extension(desk): Extension<Arc<Desk>>,
) -> Result<Json<Vec<CardView>>, Problem> {
    Ok(Json(cards::cards(&desk, state.db.pool()).await?))
}
