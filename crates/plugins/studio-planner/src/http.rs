use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::{Extension, Json};
use serde::Deserialize;
use studio_plugin::events::{Decision, DecisionKind};
use studio_plugin::{Caller, PluginState, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::MANAGE;
use crate::contract::{
    ApprovalRule, BlockRequest, CancelRequest, DecideRequest, Kind, LabPlanView, LabRequest,
    PersonalRequest, PlanOverrides, PlanPreview, Reservation, Turn,
};
use crate::directory::Directory;
use crate::error::PlannerError;
use crate::gpus::{self, Gpu, GpuForm, ShareChange};
use crate::service::{self, Actor, Ctx};
use crate::settings::PlannerSettings;

pub(crate) struct Wiring {
    pub(crate) directory: Arc<dyn Directory>,
    pub(crate) cluster: gpus::cluster::ClusterSource,
}

fn tell(
    state: &PluginState,
    people: &[Uuid],
    kind: DecisionKind,
    about: &Reservation,
    detail: &str,
) {
    for person in people {
        state.publish(
            &Decision {
                recipient: UserId::from_uuid(*person),
                kind,
                reference: about.id.to_string(),
                what: about.title.clone(),
                detail: detail.to_owned(),
            }
            .notice(),
        );
    }
}

fn when(reservation: &Reservation) -> String {
    reservation
        .starts_at
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

pub(crate) type Wired = Extension<Arc<Wiring>>;

fn ctx<'a>(state: &'a PluginState, wiring: &'a Wiring) -> Ctx<'a> {
    Ctx {
        pool: state.db.pool(),
        directory: wiring.directory.as_ref(),
    }
}

fn actor(caller: &Caller) -> Actor {
    Actor {
        id: caller.user().as_uuid(),
        manager: caller.holds(MANAGE),
    }
}

pub(crate) async fn preview(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Json(request): Json<LabRequest>,
) -> Result<Json<PlanPreview>, PlannerError> {
    let now = state.clock.now();
    service::preview(ctx(&state, &wiring), actor(&caller), &request, now)
        .await
        .map(Json)
}

pub(crate) async fn labs(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Json(request): Json<LabRequest>,
) -> Result<Json<PlanPreview>, PlannerError> {
    let now = state.clock.now();
    let booked = service::book_lab(ctx(&state, &wiring), actor(&caller), &request, now).await?;
    crate::seat_jobs::keep_ticking(state.db.pool(), now).await?;
    Ok(Json(booked))
}

pub(crate) async fn requests(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Json(request): Json<PersonalRequest>,
) -> Result<Json<Reservation>, PlannerError> {
    let now = state.clock.now();
    let reservation = service::request(ctx(&state, &wiring), actor(&caller), &request, now).await?;
    crate::seat_jobs::keep_ticking(state.db.pool(), now).await?;
    Ok(Json(reservation))
}

pub(crate) async fn blocks(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Json(request): Json<BlockRequest>,
) -> Result<Json<Reservation>, PlannerError> {
    let now = state.clock.now();
    let block = service::block(ctx(&state, &wiring), actor(&caller), &request, now).await?;
    let mut people =
        service::booked_during(ctx(&state, &wiring), block.starts_at, block.ends_at).await?;
    people.retain(|person| *person != caller.user().as_uuid());
    tell(
        &state,
        &people,
        DecisionKind::BlockCreated,
        &block,
        &format!(
            "GPU time from {} to {} is blocked: {}. Your booking in that time may need to move.",
            when(&block),
            block
                .ends_at
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default(),
            block.reason
        ),
    );
    Ok(Json(block))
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
    Extension(wiring): Wired,
    caller: Caller,
    Query(range): Query<Range>,
) -> Result<Json<Vec<Reservation>>, PlannerError> {
    service::calendar(ctx(&state, &wiring), actor(&caller), range.from, range.to)
        .await
        .map(Json)
}

pub(crate) async fn turns(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<Turn>>, PlannerError> {
    service::turns(ctx(&state, &wiring), actor(&caller), id)
        .await
        .map(Json)
}

pub(crate) async fn decide(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<DecideRequest>,
) -> Result<Json<Reservation>, PlannerError> {
    let now = state.clock.now();
    let reservation =
        service::decide(ctx(&state, &wiring), actor(&caller), id, &request, now).await?;
    let requester = service::requested_by(ctx(&state, &wiring), id).await?;
    let practice = matches!(reservation.kind, Kind::Practice | Kind::Personal);
    let kind = match (practice, request.approve) {
        (true, true) => DecisionKind::PracticeApproved,
        (true, false) => DecisionKind::PracticeDeclined,
        (false, true) => DecisionKind::ReservationApproved,
        (false, false) => DecisionKind::ReservationDeclined,
    };
    let detail = if request.approve {
        format!(
            "{} on {} is approved.",
            reservation.title,
            when(&reservation)
        )
    } else {
        format!(
            "{} on {} is declined. Reason: {}",
            reservation.title,
            when(&reservation),
            reservation.reason
        )
    };
    tell(&state, &[requester], kind, &reservation, &detail);
    Ok(Json(reservation))
}

pub(crate) async fn cancel(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<CancelRequest>,
) -> Result<Json<Reservation>, PlannerError> {
    let now = state.clock.now();
    let cancelled = service::cancel(
        ctx(&state, &wiring),
        actor(&caller),
        id,
        &request.reason,
        now,
    )
    .await?;
    let reservation = &cancelled.reservation;
    let mut people = cancelled.people.clone();
    people.retain(|person| *person != caller.user().as_uuid());
    tell(
        &state,
        &people,
        DecisionKind::ReservationCancelled,
        reservation,
        &format!(
            "{} on {} is cancelled and its GPU seats are free. Reason: {}",
            reservation.title,
            when(reservation),
            reservation.reason
        ),
    );
    Ok(Json(cancelled.reservation))
}

pub(crate) async fn get_settings(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
) -> Result<Json<PlannerSettings>, PlannerError> {
    service::settings(ctx(&state, &wiring)).await.map(Json)
}

pub(crate) async fn put_settings(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Json(settings): Json<PlannerSettings>,
) -> Result<Json<PlannerSettings>, PlannerError> {
    let now = state.clock.now();
    service::save_settings(ctx(&state, &wiring), actor(&caller), &settings, now)
        .await
        .map(Json)
}

pub(crate) async fn get_rules(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
) -> Result<Json<Vec<ApprovalRule>>, PlannerError> {
    service::approval_rules(ctx(&state, &wiring))
        .await
        .map(Json)
}

pub(crate) async fn put_rules(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Json(rules): Json<Vec<ApprovalRule>>,
) -> Result<Json<Vec<ApprovalRule>>, PlannerError> {
    let now = state.clock.now();
    service::save_approval_rules(ctx(&state, &wiring), actor(&caller), &rules, now)
        .await
        .map(Json)
}

pub(crate) async fn preview_import(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
) -> Result<Json<gpus::import::ImportPreview>, PlannerError> {
    let nodes = gpus::cluster::read_nodes(&wiring.cluster).await?;
    let inventory = gpus::store::list(ctx(&state, &wiring), state.clock.now()).await?;
    Ok(Json(gpus::import::preview(
        wiring.cluster.label(),
        nodes,
        &inventory,
    )))
}

pub(crate) async fn apply_import(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Json(request): Json<gpus::import::ImportRequest>,
) -> Result<Json<gpus::import::ImportResult>, PlannerError> {
    let nodes = gpus::cluster::read_nodes(&wiring.cluster).await?;
    let applied = gpus::import::apply(
        ctx(&state, &wiring),
        actor(&caller),
        wiring.cluster.label(),
        nodes,
        &request,
        state.clock.now(),
    )
    .await?;
    for changed in &applied.changed {
        notify_stranded(&state, &changed.stranded);
    }
    if let Some(failure) = applied.failure {
        return Err(failure);
    }
    Ok(Json(applied.result))
}

fn told_stranded(state: &PluginState, changed: gpus::Changed) -> Json<Gpu> {
    notify_stranded(state, &changed.stranded);
    Json(changed.gpu)
}

fn notify_stranded(state: &PluginState, stranded: &[gpus::Stranded]) {
    let format = |at: OffsetDateTime| {
        at.format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default()
    };
    let mut labs: Vec<(Uuid, Uuid, String, usize, OffsetDateTime)> = Vec::new();
    for turn in stranded {
        state.publish(
            &Decision {
                recipient: UserId::from_uuid(turn.student),
                kind: DecisionKind::TurnStranded,
                reference: turn.turn.to_string(),
                what: turn.title.clone(),
                detail: format!(
                    "Your GPU turn in {} from {} to {} cannot run because its GPU was taken out of service. Your turn is kept; ask your mentor to re-plan the lab or book a catch-up turn.",
                    turn.title,
                    format(turn.starts_at),
                    format(turn.ends_at)
                ),
            }
            .notice(),
        );
        match labs.iter_mut().find(|lab| lab.0 == turn.reservation) {
            Some(lab) => {
                lab.3 += 1;
                lab.4 = lab.4.min(turn.starts_at);
            }
            None => labs.push((
                turn.reservation,
                turn.mentor,
                turn.title.clone(),
                1,
                turn.starts_at,
            )),
        }
    }
    for (reservation, mentor, title, count, first) in labs {
        state.publish(
            &Decision {
                recipient: UserId::from_uuid(mentor),
                kind: DecisionKind::TurnStranded,
                reference: reservation.to_string(),
                what: title.clone(),
                detail: format!(
                    "{count} confirmed GPU turns in {title}, the first from {}, lost their GPU when an administrator took it out of service. Re-plan the lab so the students get new turns.",
                    format(first)
                ),
            }
            .notice(),
        );
    }
}

pub(crate) async fn list_gpus(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
) -> Result<Json<Vec<Gpu>>, PlannerError> {
    gpus::store::list(ctx(&state, &wiring), state.clock.now())
        .await
        .map(Json)
}

pub(crate) async fn add_gpu(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Json(form): Json<GpuForm>,
) -> Result<Json<Gpu>, PlannerError> {
    gpus::store::add(
        ctx(&state, &wiring),
        actor(&caller),
        &form,
        state.clock.now(),
    )
    .await
    .map(Json)
}

pub(crate) async fn edit_gpu(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<String>,
    Json(form): Json<GpuForm>,
) -> Result<Json<Gpu>, PlannerError> {
    gpus::store::edit(
        ctx(&state, &wiring),
        actor(&caller),
        &id,
        &form,
        state.clock.now(),
    )
    .await
    .map(|changed| told_stranded(&state, changed))
}

pub(crate) async fn regenerate_shares(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<String>,
    Json(change): Json<ShareChange>,
) -> Result<Json<Gpu>, PlannerError> {
    gpus::store::regenerate(
        ctx(&state, &wiring),
        actor(&caller),
        &id,
        &change,
        state.clock.now(),
    )
    .await
    .map(|changed| told_stranded(&state, changed))
}

pub(crate) async fn change_share(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<String>,
    Json(change): Json<ShareChange>,
) -> Result<Json<Gpu>, PlannerError> {
    gpus::store::change_share(
        ctx(&state, &wiring),
        actor(&caller),
        &id,
        &change,
        state.clock.now(),
    )
    .await
    .map(|changed| told_stranded(&state, changed))
}

pub(crate) async fn get_plan(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<Json<LabPlanView>, PlannerError> {
    crate::lab_plan::lab_plan(ctx(&state, &wiring), actor(&caller), id, state.clock.now())
        .await
        .map(Json)
}

pub(crate) async fn preview_plan(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(overrides): Json<PlanOverrides>,
) -> Result<Json<LabPlanView>, PlannerError> {
    crate::lab_plan::preview_plan(
        ctx(&state, &wiring),
        actor(&caller),
        id,
        &overrides,
        state.clock.now(),
    )
    .await
    .map(Json)
}

pub(crate) async fn put_plan(
    State(state): State<PluginState>,
    Extension(wiring): Wired,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(overrides): Json<PlanOverrides>,
) -> Result<Json<LabPlanView>, PlannerError> {
    let saved = crate::lab_plan::save_plan(
        ctx(&state, &wiring),
        actor(&caller),
        id,
        &overrides,
        state.clock.as_ref(),
    )
    .await?;
    let reservation = &saved.reservation;
    let format = |at: OffsetDateTime| {
        at.format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default()
    };
    for moved in &saved.moved {
        let detail = match moved.change {
            crate::lab_plan::Change::Moved => format!(
                "Your GPU turn in {} now runs from {} to {}.",
                reservation.title,
                format(moved.starts_at),
                format(moved.ends_at)
            ),
            crate::lab_plan::Change::Added => format!(
                "You now have a GPU turn in {} from {} to {}.",
                reservation.title,
                format(moved.starts_at),
                format(moved.ends_at)
            ),
            crate::lab_plan::Change::Removed => format!(
                "Your GPU turn in {} from {} to {} was removed when the lab was re-planned.",
                reservation.title,
                format(moved.starts_at),
                format(moved.ends_at)
            ),
        };
        tell(
            &state,
            &[moved.user],
            DecisionKind::TurnMoved,
            reservation,
            &detail,
        );
    }
    Ok(Json(saved.view))
}
