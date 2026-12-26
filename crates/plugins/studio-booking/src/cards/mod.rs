pub(crate) mod store;

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use sqlx::PgPool;
use studio_compute::cards::{CardOps, ENGINE_NAMESPACE, LayoutRun, engine_pod};
use studio_compute::labels::Labels;
use studio_compute::names::{LabelKey, LabelValue, ResourceName};
use studio_compute::provider::ComputeError;
use studio_compute::workload::{Workload, WorkloadKind, WorkloadPhase};
use studio_db::DbError;
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::{Job, UserId};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::desk::Desk;
use crate::domain::cards::{
    Act, Answer, Card, CardState, Choice, Hold, JobPhase, Observed, RESLICE_LEAD, RESLICE_LIMIT,
    Request, Rules, Size, answer, menu as size_menu, node_layout, step,
};
use crate::domain::names::{BookingId, Pool, SliceId};
use crate::domain::slice::BOOKING_LABEL;
use crate::domain::slot::TimeSlot;
use crate::error::BookingError;
use crate::jobs::TendCards;
use crate::service;
use crate::sessions;
use store::{HoldRow, NewHold};

pub const CARD_LABEL: &str = "studio.reva.edu.in/card";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HoldView {
    pub id: BookingId,
    pub card: String,
    pub size_gb: u16,
    pub lab: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
    pub failure: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CardView {
    pub id: String,
    pub node: String,
    pub gpu: u8,
    pub engine: String,
    pub lendable: bool,
    pub lab: bool,
    pub state: CardState,
    pub layout_gb: Option<u16>,
}

#[derive(Clone, Copy, Debug)]
pub enum Wants {
    Size(Size),
    Lab { students: u32 },
}

pub fn rules(desk: &Desk, now: OffsetDateTime) -> Rules {
    Rules {
        offset: desk.settings.offset(),
        now,
        horizon: now + Duration::days(i64::from(desk.settings.days_ahead.get())),
    }
}

pub fn slot(
    desk: &Desk,
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<TimeSlot, BookingError> {
    if starts_at <= now || ends_at > rules(desk, now).horizon {
        return Err(BookingError::CardSlot);
    }
    TimeSlot::new(starts_at, ends_at).map_err(|_| BookingError::CardSlot)
}

pub fn size(gb: u16) -> Result<Size, BookingError> {
    Size::from_gb(gb).ok_or(BookingError::NoSuchSize(gb))
}

pub async fn menu(
    desk: &Desk,
    db: &PgPool,
    slot: TimeSlot,
    now: OffsetDateTime,
) -> Result<Vec<Choice>, BookingError> {
    lent(desk)?;
    let holds = holds(&store::open_holds(db).await?)?;
    Ok(size_menu(
        &desk.settings.cards,
        &holds,
        slot,
        rules(desk, now),
    ))
}

pub async fn book(
    desk: &Desk,
    db: &PgPool,
    user: UserId,
    wants: Wants,
    slot: TimeSlot,
    now: OffsetDateTime,
) -> Result<HoldView, BookingError> {
    lent(desk)?;
    let (size, lab, students) = match wants {
        Wants::Size(size) => (size, false, None),
        Wants::Lab { students } => (
            Size::for_class(students),
            true,
            Some(i32::try_from(students).unwrap_or(i32::MAX)),
        ),
    };
    let request = Request { size, slot, lab };
    let mut transaction = db.begin().await?;
    store::lock(&mut transaction).await?;
    if !lab {
        let left = service::available(desk, &mut transaction, user, Pool::Researcher, now).await?;
        service::require(left, slot.minutes())?;
    }
    store::ensure_cards(&mut *transaction, &card_ids(desk), now).await?;
    let holds = holds(&store::open_holds(&mut *transaction).await?)?;
    let card = match answer(&desk.settings.cards, &holds, request, rules(desk, now)) {
        Answer::Available { card } => card,
        Answer::NextSlot { starts_at, .. } => {
            return Err(BookingError::CardTaken(format!(
                "No {size} share can be ready at that time. The next feasible slot starts at {}.",
                local(desk, starts_at)
            )));
        }
        Answer::Unavailable => {
            return Err(BookingError::CardTaken(format!(
                "No {size} share is free in the days open for booking. Pick a smaller size or ask the AI Lab administrators."
            )));
        }
    };
    let hold = Hold {
        card,
        size,
        slot,
        lab,
    };
    let id = BookingId::generate();
    store::insert_hold(
        &mut *transaction,
        &NewHold {
            id,
            user,
            hold: &hold,
            students,
        },
        now,
    )
    .await?;
    transaction.commit().await?;
    keep_tending(db, slot.start() - RESLICE_LEAD).await?;
    keep_tending(db, now).await?;
    Ok(view(id, &hold, None))
}

pub async fn release(
    db: &PgPool,
    user: UserId,
    id: BookingId,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    if store::end_hold(db, id, Some(user), now).await? {
        keep_tending(db, now).await
    } else {
        Err(BookingError::NotFound(id))
    }
}

pub async fn mine(
    db: &PgPool,
    user: UserId,
    now: OffsetDateTime,
) -> Result<Vec<HoldView>, BookingError> {
    store::my_holds(db, user, now)
        .await?
        .iter()
        .map(|row| Ok(view(row.id(), &row.hold()?, row.failure.clone())))
        .collect()
}

pub async fn cards(desk: &Desk, db: &PgPool) -> Result<Vec<CardView>, BookingError> {
    let rows = store::cards(db).await?;
    Ok(desk
        .settings
        .cards
        .iter()
        .map(|card| {
            let row = rows.iter().find(|row| row.id == card.id.as_str());
            CardView {
                id: card.id.to_string(),
                node: card.node.as_str().to_owned(),
                gpu: card.gpu_index,
                engine: card.engine.clone(),
                lendable: card.lendable,
                lab: card.lab,
                state: row.map_or(CardState::Serving, |row| row.state),
                layout_gb: row.and_then(|row| row.layout).map(Size::gb),
            }
        })
        .collect())
}

pub async fn tend(
    desk: &Desk,
    db: &PgPool,
    now: OffsetDateTime,
) -> Result<Vec<String>, BookingError> {
    let Some(ops) = desk.cards.as_deref() else {
        return Ok(Vec::new());
    };
    store::ensure_cards(db, &card_ids(desk), now).await?;
    store::end_finished(db, now).await?;
    let sessions =
        sessions::running(desk.compute.as_ref(), &desk.settings.sessions.namespace).await?;
    let closed = store::closed_sessions(db).await?;
    let tuning = finetune_jobs(desk, db).await?;
    end_done_holds(db, &sessions, &closed, now).await?;
    let open = store::open_holds(db).await?;
    let stored = store::cards(db).await?;
    let mut rows: BTreeMap<String, (CardState, Option<Size>)> = stored
        .iter()
        .map(|row| (row.id.clone(), (row.state, row.layout)))
        .collect();
    let mut done = Vec::new();
    for card in desk.settings.cards.iter().filter(|card| card.lendable) {
        let (state, layout) = rows
            .get(card.id.as_str())
            .copied()
            .unwrap_or((CardState::Serving, None));
        let row = stored.iter().find(|row| row.id == card.id.as_str());
        let on_card: Vec<&HoldRow> = open
            .iter()
            .filter(|row| row.card_id == card.id.as_str())
            .collect();
        let wanted = on_card
            .iter()
            .find(|row| row.starts_at - RESLICE_LEAD <= now && now < row.ends_at)
            .map(|row| row.size);
        let lending = state == CardState::Serving && wanted.is_some();
        let Ok(stopped) = engine_of(desk, ops, card, row, lending).await else {
            continue;
        };
        let card_sessions: Vec<&Workload> = sessions
            .iter()
            .filter(|workload| on(workload, &card.id) && live(workload))
            .collect();
        let card_jobs = tuning
            .iter()
            .filter(|(on_card, _)| on_card == card.id.as_str())
            .count();
        let seen = Observed {
            state,
            layout,
            wanted,
            engine_pods: match &stopped {
                Some(engine) if state == CardState::Draining => ops.engine_pods(engine).await?,
                _ => 0,
            },
            sessions: u32::try_from(card_sessions.len() + card_jobs).unwrap_or(u32::MAX),
            job: layout_phase(ops, card, state).await?,
            overdue: state == CardState::Reslicing
                && row.is_some_and(|row| row.changed_at + RESLICE_LIMIT <= now),
        };
        let next = step(seen);
        if (next.state, next.layout) != (state, layout) {
            rows.insert(card.id.to_string(), (next.state, next.layout));
            let engine =
                (next.state != CardState::Serving).then(|| stopped.as_deref().unwrap_or(""));
            store::save_card(db, card.id.as_str(), next.state, next.layout, engine, now).await?;
            done.push(format!("{} is now {:?}", card.id, next.state));
        }
        if state == CardState::Reslicing && next.state == CardState::Restoring {
            give_up(db, card, &on_card, seen.overdue, now).await?;
        }
        for act in &next.acts {
            perform(
                desk,
                ops,
                card,
                stopped.as_deref(),
                *act,
                &rows,
                &card_sessions,
            )
            .await?;
        }
        if next.state == CardState::Lent && next.layout.is_some() && next.layout == wanted {
            let startable: Vec<&HoldRow> = on_card
                .iter()
                .copied()
                .filter(|row| !closed.contains(&row.id))
                .collect();
            start_sessions(desk, db, card, &startable, &sessions, now).await?;
        }
    }
    if rows.values().any(|(state, _)| *state != CardState::Serving) || !open.is_empty() {
        keep_tending(db, now + Duration::MINUTE).await?;
    }
    Ok(done)
}

async fn finetune_jobs(desk: &Desk, db: &PgPool) -> Result<Vec<(String, Uuid)>, BookingError> {
    let Some(namespace) = &desk.finetune else {
        return Ok(Vec::new());
    };
    let jobs: Vec<Uuid> = sessions::running(desk.compute.as_ref(), namespace)
        .await?
        .iter()
        .filter(|workload| workload.spec.kind == WorkloadKind::BatchJob && live(workload))
        .filter_map(|workload| {
            workload
                .spec
                .labels
                .iter()
                .find(|(key, _)| key.as_str() == BOOKING_LABEL)
                .and_then(|(_, value)| Uuid::parse_str(value.as_str()).ok())
        })
        .collect();
    if jobs.is_empty() {
        return Ok(Vec::new());
    }
    Ok(store::cards_of(db, &jobs)
        .await?
        .into_iter()
        .map(|(hold, card)| (card, hold))
        .collect())
}

async fn end_done_holds(
    db: &PgPool,
    sessions: &[Workload],
    closed: &[Uuid],
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    for row in store::open_holds(db).await? {
        let finished = row.session_started_at.is_some()
            && !closed.contains(&row.id)
            && session_of(sessions, row.id()).is_none_or(|workload| {
                matches!(
                    workload.phase,
                    WorkloadPhase::Succeeded | WorkloadPhase::Failed(_)
                )
            });
        if finished {
            store::end_hold(db, row.id(), None, now).await?;
        }
    }
    Ok(())
}

async fn engine_of(
    desk: &Desk,
    ops: &dyn CardOps,
    card: &Card,
    row: Option<&store::CardRow>,
    lending: bool,
) -> Result<Option<String>, ()> {
    if lending {
        return occupant(desk, ops, card).await.map_err(|reason| {
            tracing::warn!(card = %card.id, %reason, "the card is not lent: its engine's GPU is unknown, so nothing was drained");
        });
    }
    Ok(match row.and_then(|row| row.engine.as_deref()) {
        Some("") => None,
        Some(engine) => Some(engine.to_owned()),
        None => Some(card.engine.clone()),
    })
}

async fn layout_phase(
    ops: &dyn CardOps,
    card: &Card,
    state: CardState,
) -> Result<Option<JobPhase>, BookingError> {
    if !matches!(state, CardState::Reslicing | CardState::Restoring) {
        return Ok(None);
    }
    Ok(ops.layout_run(&card.node).await?.map(|run| match run {
        LayoutRun::Running => JobPhase::Running,
        LayoutRun::Succeeded => JobPhase::Succeeded,
        LayoutRun::Failed => JobPhase::Failed,
    }))
}

async fn give_up(
    db: &PgPool,
    card: &Card,
    on_card: &[&HoldRow],
    overdue: bool,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    let reason = if overdue {
        format!(
            "Card {} could not be re-sliced within {} minutes, so it was given back to inference.",
            card.id,
            RESLICE_LIMIT.whole_minutes()
        )
    } else {
        format!(
            "Card {} was not re-sliced before the booking ended, so it was given back to inference.",
            card.id
        )
    };
    tracing::warn!(card = %card.id, %reason, "card loan gave up re-slicing");
    for hold in on_card
        .iter()
        .filter(|row| row.starts_at - RESLICE_LEAD <= now && now < row.ends_at)
    {
        store::fail_hold(db, hold.id(), &reason, now).await?;
    }
    Ok(())
}

async fn occupant(desk: &Desk, ops: &dyn CardOps, card: &Card) -> Result<Option<String>, String> {
    let engines: BTreeSet<&str> = desk
        .settings
        .cards
        .iter()
        .filter(|other| other.node == card.node)
        .map(|other| other.engine.as_str())
        .collect();
    if engines.len() < 2 {
        return Ok(Some(card.engine.clone()));
    }
    let snapshot = desk
        .metrics
        .cluster_now()
        .await
        .map_err(|error| format!("the GPU metrics could not be read: {error}"))?;
    let mut here = None;
    for engine in engines {
        let gpus: BTreeSet<u32> = snapshot
            .gpus
            .iter()
            .filter(|unit| {
                unit.device.node == card.node
                    && unit.holders.iter().any(|pod| {
                        pod.namespace == ENGINE_NAMESPACE && engine_pod(engine, &pod.pod)
                    })
            })
            .map(|unit| unit.device.index)
            .collect();
        match gpus.len() {
            0 if ops
                .engine_pods(engine)
                .await
                .map_err(|error| error.to_string())?
                == 0 => {}
            0 => {
                return Err(format!(
                    "{engine} is running but no GPU on {} reports its pod",
                    card.node.as_str()
                ));
            }
            1 if gpus.contains(&u32::from(card.gpu_index)) => here = Some(engine.to_owned()),
            1 => {}
            _ => {
                return Err(format!(
                    "{engine} holds more than one GPU on {}",
                    card.node.as_str()
                ));
            }
        }
    }
    Ok(here)
}

async fn perform(
    desk: &Desk,
    ops: &dyn CardOps,
    card: &Card,
    engine: Option<&str>,
    act: Act,
    rows: &BTreeMap<String, (CardState, Option<Size>)>,
    card_sessions: &[&Workload],
) -> Result<(), BookingError> {
    match act {
        Act::StopEngine | Act::StartEngine => {
            if let Some(engine) = engine {
                let replicas = u32::from(act == Act::StartEngine);
                ops.scale_engine(engine, replicas).await?;
            }
        }
        Act::Slice(_) | Act::Unslice => {
            let node: Vec<(&Card, Option<Size>)> = desk
                .settings
                .cards
                .iter()
                .filter(|other| other.node == card.node)
                .map(|other| {
                    let target = rows.get(other.id.as_str()).and_then(|(state, layout)| {
                        matches!(state, CardState::Reslicing | CardState::Lent)
                            .then_some(*layout)
                            .flatten()
                    });
                    (other, target)
                })
                .collect();
            ops.write_layout(&card.node, &node_layout(&node)).await?;
        }
        Act::RestartExporter => ops.restart_exporter(&card.node).await?,
        Act::StopSessions => {
            for workload in card_sessions {
                sessions::stop_named(
                    desk.compute.as_ref(),
                    &desk.settings.sessions,
                    &workload.spec.name,
                )
                .await?;
            }
        }
    }
    Ok(())
}

async fn start_sessions(
    desk: &Desk,
    db: &PgPool,
    card: &Card,
    on_card: &[&HoldRow],
    running: &[Workload],
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    for row in on_card
        .iter()
        .filter(|row| !row.lab && row.starts_at <= now && row.session_started_at.is_none())
    {
        if session_of(running, row.id()).is_some() {
            continue;
        }
        let labels = Labels::new().with(
            LabelKey::new(CARD_LABEL).map_err(invalid)?,
            LabelValue::new(card.id.to_string()).map_err(invalid)?,
        );
        let resource = ResourceName::new(row.size.resource()).map_err(invalid)?;
        let spec = desk
            .settings
            .sessions
            .spec_on(
                row.id(),
                UserId::from_uuid(row.user_id),
                &resource,
                &card.node,
                labels,
            )
            .map_err(invalid)?;
        sessions::start(desk.compute.as_ref(), &spec).await?;
        store::session_started(db, row.id(), now).await?;
    }
    Ok(())
}

pub async fn keep_tending(db: &PgPool, at: OffsetDateTime) -> Result<(), BookingError> {
    let at = at
        .replace_second(0)
        .and_then(|at| at.replace_nanosecond(0))
        .unwrap_or(at);
    let payload = serde_json::to_value(TendCards {}).map_err(invalid)?;
    let key = format!("cards-{}", at.unix_timestamp());
    match studio_db::store::enqueue_job(
        db,
        &NewJob {
            id: JobId::generate(),
            kind: TendCards::KIND,
            idempotency_key: &key,
            payload: &payload,
            max_attempts: TendCards::MAX_ATTEMPTS,
            run_at: at,
        },
    )
    .await
    {
        Ok(_) | Err(DbError::EnqueueRace { .. }) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn lent(desk: &Desk) -> Result<(), BookingError> {
    if desk.settings.cards.iter().any(|card| card.lendable) {
        Ok(())
    } else {
        Err(BookingError::CardsOff)
    }
}

fn card_ids(desk: &Desk) -> Vec<String> {
    desk.settings
        .cards
        .iter()
        .map(|card| card.id.to_string())
        .collect()
}

fn holds(rows: &[HoldRow]) -> Result<Vec<Hold>, BookingError> {
    rows.iter().map(HoldRow::hold).collect()
}

fn view(id: BookingId, hold: &Hold, failure: Option<String>) -> HoldView {
    HoldView {
        id,
        card: hold.card.to_string(),
        size_gb: hold.size.gb(),
        lab: hold.lab,
        starts_at: hold.slot.start(),
        ends_at: hold.slot.end(),
        failure,
    }
}

fn local(desk: &Desk, at: OffsetDateTime) -> String {
    at.to_offset(desk.settings.offset())
        .format(&Rfc3339)
        .unwrap_or_else(|_| at.to_string())
}

fn session_of(workloads: &[Workload], id: BookingId) -> Option<&Workload> {
    let name = sessions::workload_name(id).ok()?;
    workloads.iter().find(|workload| workload.spec.name == name)
}

fn on(workload: &Workload, card: &SliceId) -> bool {
    workload
        .spec
        .labels
        .iter()
        .any(|(key, value)| key.as_str() == CARD_LABEL && value.as_str() == card.as_str())
}

fn live(workload: &Workload) -> bool {
    !matches!(
        workload.phase,
        WorkloadPhase::Succeeded | WorkloadPhase::Failed(_)
    )
}

fn invalid(error: impl std::fmt::Display) -> BookingError {
    BookingError::Compute(ComputeError::Rejected(error.to_string()))
}
