use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{FreedSeat, Step, Timing, TurnFacts, Waiter, advance, reassign};
use crate::contract::TurnState;
use crate::directory::Directory;
use crate::error::PlannerError;
use crate::settings::{PlannerSettings, SETTINGS_NAME};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveTurn {
    pub id: Uuid,
    pub reservation: Uuid,
    pub user: Option<Uuid>,
    pub share: String,
    pub slot: i16,
    pub experiment: Option<Uuid>,
    pub facts: TurnFacts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub turn: Uuid,
    pub user: Option<Uuid>,
    pub step: Step,
    pub starts_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeatNow {
    pub turn: Option<SeatTurnRow>,
    pub lab_ends_at: Option<OffsetDateTime>,
    pub waiting: bool,
    pub settings: PlannerSettings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeatTurnRow {
    pub id: Uuid,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
    pub state: TurnState,
    pub gpu_gb: u16,
}

pub async fn settings(
    pool: &PgPool,
    directory: &dyn Directory,
) -> Result<PlannerSettings, PlannerError> {
    Ok(directory
        .setting(pool, SETTINGS_NAME)
        .await?
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

fn state_of(text: &str) -> Result<TurnState, PlannerError> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| PlannerError::Invalid(format!("unknown turn state {text}")))
}

fn text_of(state: TurnState) -> String {
    serde_json::to_value(state)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

const LIVE_TURNS: &str = "SELECT t.id, t.reservation_id, t.user_id, t.share_id, t.slot, t.experiment_id, \
     t.state::text AS state, t.starts_at, t.ends_at, p.joined_at, p.last_seen_at, r.ends_at AS lab_ends_at \
     FROM planner_turns t \
     JOIN planner_reservations r ON r.id = t.reservation_id \
     LEFT JOIN planner_seat_presence p ON p.turn_id = t.id \
     WHERE t.state IN ('planned', 'notified', 'active') AND t.starts_at <= $1 \
     ORDER BY t.starts_at, t.id";

fn live_turn(row: &PgRow) -> Result<LiveTurn, PlannerError> {
    let state: String = row.try_get("state")?;
    Ok(LiveTurn {
        id: row.try_get("id")?,
        reservation: row.try_get("reservation_id")?,
        user: row.try_get("user_id")?,
        share: row.try_get("share_id")?,
        slot: row.try_get("slot")?,
        experiment: row.try_get("experiment_id")?,
        facts: TurnFacts {
            state: state_of(&state)?,
            starts_at: row.try_get("starts_at")?,
            ends_at: row.try_get("ends_at")?,
            joined_at: row.try_get("joined_at")?,
            last_seen_at: row.try_get("last_seen_at")?,
            lab_ends_at: row.try_get("lab_ends_at")?,
        },
    })
}

pub(crate) async fn lock_seats(connection: &mut PgConnection) -> Result<(), PlannerError> {
    sqlx::query("SET LOCAL lock_timeout = '4s'")
        .execute(&mut *connection)
        .await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('planner_calendar'))")
        .execute(&mut *connection)
        .await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('planner_seats'))")
        .execute(&mut *connection)
        .await?;
    Ok(())
}

async fn set_state(
    connection: &mut PgConnection,
    turn: Uuid,
    state: TurnState,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    sqlx::query(
        "UPDATE planner_turns SET state = $2::planner_turn_state, updated_at = $3 WHERE id = $1",
    )
    .bind(turn)
    .bind(text_of(state))
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

pub(crate) async fn event(
    connection: &mut PgConnection,
    turn: Uuid,
    kind: &str,
    actor: Option<Uuid>,
    detail: serde_json::Value,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    sqlx::query(
        "INSERT INTO planner_seat_events (id, turn_id, kind, actor_id, detail, at) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::now_v7())
    .bind(turn)
    .bind(kind)
    .bind(actor)
    .bind(detail)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

async fn waiting(
    connection: &mut PgConnection,
    now: OffsetDateTime,
) -> Result<Vec<Waiter>, PlannerError> {
    let rows = sqlx::query(
        "SELECT w.reservation_id, w.user_id, w.since FROM planner_seat_waiting w \
         WHERE NOT EXISTS (SELECT 1 FROM planner_turns t WHERE t.reservation_id = w.reservation_id \
           AND t.user_id = w.user_id AND t.state IN ('planned', 'notified', 'active') AND t.ends_at > $1)",
    )
    .bind(now)
    .fetch_all(&mut *connection)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Waiter {
                reservation: row.try_get("reservation_id")?,
                user: row.try_get("user_id")?,
                since: row.try_get("since")?,
            })
        })
        .collect()
}

pub fn seat_groups(freed: &[LiveTurn]) -> Vec<Vec<&LiveTurn>> {
    let mut groups: Vec<Vec<&LiveTurn>> = Vec::new();
    for turn in freed {
        match groups.iter_mut().find(|group| {
            group.first().is_some_and(|first| {
                first.reservation == turn.reservation
                    && first.user == turn.user
                    && first.facts.starts_at == turn.facts.starts_at
            })
        }) {
            Some(group) => group.push(turn),
            None => groups.push(vec![turn]),
        }
    }
    groups
}

async fn give_freed(
    connection: &mut PgConnection,
    freed: &[LiveTurn],
    now: OffsetDateTime,
) -> Result<Vec<Moved>, PlannerError> {
    if freed.is_empty() {
        return Ok(Vec::new());
    }
    let groups = seat_groups(freed);
    let seats: Vec<FreedSeat> = groups
        .iter()
        .filter_map(|group| group.first())
        .map(|turn| FreedSeat {
            reservation: turn.reservation,
            ends_at: turn.facts.ends_at.min(turn.facts.lab_ends_at),
        })
        .collect();
    let mut given = Vec::new();
    for (index, user) in reassign(&seats, &waiting(connection, now).await?, now) {
        let (Some(group), Some(seat)) = (groups.get(index), seats.get(index)) else {
            continue;
        };
        let mut first = None;
        for from in group {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO planner_turns (id, reservation_id, experiment_id, user_id, share_id, slot, starts_at, ends_at, state) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'active')",
            )
            .bind(id)
            .bind(from.reservation)
            .bind(from.experiment)
            .bind(user)
            .bind(&from.share)
            .bind(from.slot)
            .bind(now)
            .bind(seat.ends_at)
            .execute(&mut *connection)
            .await?;
            event(
                connection,
                from.id,
                "reassigned",
                None,
                json!({ "to": user, "turn": id }),
                now,
            )
            .await?;
            first.get_or_insert(id);
        }
        sqlx::query("DELETE FROM planner_seat_waiting WHERE reservation_id = $1 AND user_id = $2")
            .bind(seat.reservation)
            .bind(user)
            .execute(&mut *connection)
            .await?;
        if let Some(id) = first {
            given.push(Moved {
                turn: id,
                user: Some(user),
                step: Step::Activate,
                starts_at: now,
            });
        }
    }
    Ok(given)
}

pub async fn tick(
    pool: &PgPool,
    directory: &dyn Directory,
    now: OffsetDateTime,
) -> Result<Vec<Moved>, PlannerError> {
    let settings = settings(pool, directory).await?;
    let timing = Timing::of(&settings);
    let mut work = pool.begin().await?;
    lock_seats(&mut work).await?;
    let rows = sqlx::query(LIVE_TURNS)
        .bind(now + timing.notice)
        .fetch_all(&mut *work)
        .await?;
    let turns = rows.iter().map(live_turn).collect::<Result<Vec<_>, _>>()?;
    let mut moved = Vec::new();
    let mut freed = Vec::new();
    for turn in turns {
        let steps = advance(&turn.facts, now, timing);
        let Some(last) = steps.last().copied() else {
            continue;
        };
        set_state(&mut work, turn.id, last.becomes(), now).await?;
        for step in &steps {
            if let Some(kind) = step.event() {
                event(&mut work, turn.id, kind, None, json!({}), now).await?;
            }
        }
        if last.frees_seat() {
            freed.push(turn.clone());
        }
        moved.extend(steps.iter().map(|step| Moved {
            turn: turn.id,
            user: turn.user,
            step: *step,
            starts_at: turn.facts.starts_at,
        }));
    }
    moved.extend(give_freed(&mut work, &freed, now).await?);
    sqlx::query(
        "DELETE FROM planner_seat_waiting w USING planner_reservations r \
         WHERE r.id = w.reservation_id AND r.ends_at <= $1",
    )
    .bind(now)
    .execute(&mut *work)
    .await?;
    work.commit().await?;
    Ok(moved)
}

pub async fn any_live(pool: &PgPool, now: OffsetDateTime) -> Result<bool, PlannerError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM planner_turns WHERE state IN ('planned', 'notified', 'active') AND ends_at > $1)",
    )
    .bind(now)
    .fetch_one(pool)
    .await?)
}

const STUDENT_TURN: &str = "SELECT t.id, t.reservation_id, t.state::text AS state, t.starts_at, t.ends_at, \
     (SELECT COUNT(*) FROM planner_turns o WHERE o.reservation_id = t.reservation_id AND o.user_id = t.user_id \
        AND o.starts_at = t.starts_at AND o.state = t.state)::integer AS slots, s.memory_gb \
     FROM planner_turns t \
     JOIN planner_reservations r ON r.id = t.reservation_id \
     JOIN planner_shares s ON s.id = t.share_id \
     WHERE t.user_id = $1 AND r.lab_id = $2 AND r.state = 'confirmed' \
       AND t.state IN ('planned', 'notified', 'active') AND t.ends_at > $3 \
     ORDER BY t.starts_at, t.id LIMIT 1";

pub async fn seen(
    pool: &PgPool,
    directory: &dyn Directory,
    student: Uuid,
    lab: Uuid,
    now: OffsetDateTime,
) -> Result<SeatNow, PlannerError> {
    let settings = settings(pool, directory).await?;
    let mut work = pool.begin().await?;
    lock_seats(&mut work).await?;
    let row = sqlx::query(STUDENT_TURN)
        .bind(student)
        .bind(lab)
        .bind(now)
        .fetch_optional(&mut *work)
        .await?;
    let turn = match row {
        Some(row) => {
            let state = state_of(&row.try_get::<String, _>("state")?)?;
            let id: Uuid = row.try_get("id")?;
            if state == TurnState::Active {
                let reservation: Uuid = row.try_get("reservation_id")?;
                let starts_at: OffsetDateTime = row.try_get("starts_at")?;
                let joined: Vec<bool> = sqlx::query_scalar(
                    "INSERT INTO planner_seat_presence (turn_id, joined_at, last_seen_at) \
                     SELECT t.id, $4, $4 FROM planner_turns t \
                     WHERE t.reservation_id = $1 AND t.user_id = $2 AND t.starts_at = $3 AND t.state = 'active' \
                     ON CONFLICT (turn_id) DO UPDATE SET last_seen_at = GREATEST(planner_seat_presence.last_seen_at, $4) \
                     RETURNING (xmax = 0)",
                )
                .bind(reservation)
                .bind(student)
                .bind(starts_at)
                .bind(now)
                .fetch_all(&mut *work)
                .await?;
                if joined.iter().any(|fresh| *fresh) {
                    event(&mut work, id, "joined", Some(student), json!({}), now).await?;
                }
            }
            let slots: i32 = row.try_get("slots")?;
            let memory: i32 = row.try_get("memory_gb")?;
            Some(SeatTurnRow {
                id,
                starts_at: row.try_get("starts_at")?,
                ends_at: row.try_get("ends_at")?,
                state,
                gpu_gb: u16::try_from(slots.max(1) * memory / 4).unwrap_or(u16::MAX),
            })
        }
        None => None,
    };
    let lab_ends_at: Option<OffsetDateTime> = sqlx::query_scalar(
        "SELECT MAX(r.ends_at) FROM planner_reservations r \
         WHERE r.lab_id = $1 AND r.kind = 'lab' AND r.state = 'confirmed' \
           AND (EXISTS (SELECT 1 FROM planner_turns t WHERE t.reservation_id = r.id AND t.user_id = $2) \
             OR EXISTS (SELECT 1 FROM planner_group_members m WHERE m.reservation_id = r.id AND m.user_id = $2))",
    )
    .bind(lab)
    .bind(student)
    .fetch_one(&mut *work)
    .await?;
    sqlx::query(
        "INSERT INTO planner_lab_presence (reservation_id, user_id, joined_at, last_seen_at) \
         SELECT r.id, $2, $3, $3 FROM planner_reservations r \
         WHERE r.lab_id = $1 AND r.kind = 'lab' AND r.state = 'confirmed' AND r.starts_at <= $3 AND r.ends_at > $3 \
           AND (EXISTS (SELECT 1 FROM planner_turns t WHERE t.reservation_id = r.id AND t.user_id = $2) \
             OR EXISTS (SELECT 1 FROM planner_group_members m WHERE m.reservation_id = r.id AND m.user_id = $2)) \
         ON CONFLICT (reservation_id, user_id) DO UPDATE SET \
           seen_seconds = planner_lab_presence.seen_seconds + CASE \
             WHEN $3 > planner_lab_presence.last_seen_at AND $3 - planner_lab_presence.last_seen_at <= interval '2 minutes' \
             THEN date_part('epoch', $3 - planner_lab_presence.last_seen_at)::integer ELSE 0 END, \
           last_seen_at = GREATEST(planner_lab_presence.last_seen_at, $3)",
    )
    .bind(lab)
    .bind(student)
    .bind(now)
    .execute(&mut *work)
    .await?;
    let waiting: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM planner_seat_waiting w JOIN planner_reservations r ON r.id = w.reservation_id \
         WHERE w.user_id = $1 AND r.lab_id = $2)",
    )
    .bind(student)
    .bind(lab)
    .fetch_one(&mut *work)
    .await?;
    work.commit().await?;
    Ok(SeatNow {
        turn,
        lab_ends_at,
        waiting,
        settings,
    })
}

pub async fn give_back(
    pool: &PgPool,
    student: Uuid,
    lab: Uuid,
    now: OffsetDateTime,
) -> Result<bool, PlannerError> {
    let mut work = pool.begin().await?;
    lock_seats(&mut work).await?;
    let rows = sqlx::query(LIVE_TURNS)
        .bind(now)
        .fetch_all(&mut *work)
        .await?;
    let mine: Vec<LiveTurn> = rows
        .iter()
        .map(live_turn)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|turn| turn.user == Some(student) && turn.facts.state == TurnState::Active)
        .collect();
    let lab_of: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM planner_reservations WHERE lab_id = $1")
            .bind(lab)
            .fetch_all(&mut *work)
            .await?;
    let mine: Vec<LiveTurn> = mine
        .into_iter()
        .filter(|turn| lab_of.contains(&turn.reservation))
        .collect();
    for turn in &mine {
        set_state(&mut work, turn.id, TurnState::Released, now).await?;
        event(
            &mut work,
            turn.id,
            "gave_back",
            Some(student),
            json!({}),
            now,
        )
        .await?;
    }
    give_freed(&mut work, &mine, now).await?;
    work.commit().await?;
    Ok(!mine.is_empty())
}

pub async fn wait(
    pool: &PgPool,
    student: Uuid,
    lab: Uuid,
    now: OffsetDateTime,
) -> Result<bool, PlannerError> {
    let reservation: Option<Uuid> = sqlx::query_scalar(
        "SELECT r.id FROM planner_reservations r \
         WHERE r.lab_id = $1 AND r.kind = 'lab' AND r.state = 'confirmed' AND r.starts_at <= $3 AND r.ends_at > $3 \
           AND (EXISTS (SELECT 1 FROM planner_turns t WHERE t.reservation_id = r.id AND t.user_id = $2) \
             OR EXISTS (SELECT 1 FROM planner_group_members m WHERE m.reservation_id = r.id AND m.user_id = $2)) \
           AND NOT EXISTS (SELECT 1 FROM planner_turns t WHERE t.reservation_id = r.id AND t.user_id = $2 \
             AND t.state IN ('planned', 'notified', 'active', 'missed', 'released') AND t.ends_at > $3) \
         ORDER BY r.starts_at LIMIT 1",
    )
    .bind(lab)
    .bind(student)
    .bind(now)
    .fetch_optional(pool)
    .await?;
    let Some(reservation) = reservation else {
        return Ok(false);
    };
    sqlx::query(
        "INSERT INTO planner_seat_waiting (reservation_id, user_id, since) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(reservation)
    .bind(student)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(true)
}

pub async fn record(
    pool: &PgPool,
    turn: Uuid,
    kind: &str,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    let mut connection = pool.acquire().await?;
    event(&mut connection, turn, kind, None, json!({}), now).await
}

pub async fn holds_active(
    pool: &PgPool,
    student: Uuid,
    lab: Uuid,
    now: OffsetDateTime,
) -> Result<bool, PlannerError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM planner_turns t JOIN planner_reservations r ON r.id = t.reservation_id \
         WHERE t.user_id = $1 AND r.lab_id = $2 AND r.state = 'confirmed' AND t.state = 'active' \
           AND t.starts_at <= $3 AND t.ends_at > $3 AND r.ends_at > $3)",
    )
    .bind(student)
    .bind(lab)
    .bind(now)
    .fetch_one(pool)
    .await?)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextTurn {
    pub state: TurnState,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
    pub minutes: u32,
    pub reservation_id: Uuid,
    pub lab_title: String,
    pub lab_id: Option<Uuid>,
    pub gpu_id: String,
    pub gpu_gb: u16,
    pub share_id: String,
    pub slot: u8,
    pub slots: u8,
    pub group: Option<u32>,
    pub notice_minutes: u32,
}

const NEXT_TURN: &str = "SELECT t.reservation_id, t.state::text AS state, t.starts_at, t.ends_at, t.share_id, t.slot, \
     r.title, r.lab_id, s.gpu_id, s.memory_gb, g.number AS group_number, \
     (SELECT COUNT(*) FROM planner_turns o WHERE o.reservation_id = t.reservation_id AND o.user_id = t.user_id \
        AND o.starts_at = t.starts_at AND o.state = t.state)::integer AS slots \
     FROM planner_turns t \
     JOIN planner_reservations r ON r.id = t.reservation_id \
     JOIN planner_shares s ON s.id = t.share_id \
     LEFT JOIN planner_groups g ON g.id = t.group_id \
     WHERE t.user_id = $1 AND r.state = 'confirmed' \
       AND t.state IN ('planned', 'notified', 'active', 'missed') AND t.ends_at > $2 \
     ORDER BY (t.state = 'missed'), t.starts_at, t.share_id, t.slot LIMIT 1";

pub async fn next_turn(
    pool: &PgPool,
    directory: &dyn Directory,
    student: Uuid,
    now: OffsetDateTime,
) -> Result<Option<NextTurn>, PlannerError> {
    let settings = settings(pool, directory).await?;
    let Some(row) = sqlx::query(NEXT_TURN)
        .bind(student)
        .bind(now)
        .fetch_optional(pool)
        .await?
    else {
        return Ok(None);
    };
    let starts_at: OffsetDateTime = row.try_get("starts_at")?;
    let ends_at: OffsetDateTime = row.try_get("ends_at")?;
    let slots: i32 = row.try_get("slots")?;
    let memory: i32 = row.try_get("memory_gb")?;
    let slot: i16 = row.try_get("slot")?;
    let group: Option<i32> = row.try_get("group_number")?;
    Ok(Some(NextTurn {
        state: state_of(&row.try_get::<String, _>("state")?)?,
        starts_at,
        ends_at,
        minutes: u32::try_from((ends_at - starts_at).whole_minutes()).unwrap_or(0),
        reservation_id: row.try_get("reservation_id")?,
        lab_title: row.try_get("title")?,
        lab_id: row.try_get("lab_id")?,
        gpu_id: row.try_get("gpu_id")?,
        gpu_gb: u16::try_from(slots.max(1) * memory / 4).unwrap_or(u16::MAX),
        share_id: row.try_get("share_id")?,
        slot: u8::try_from(slot).unwrap_or(0),
        slots: u8::try_from(slots.max(1)).unwrap_or(u8::MAX),
        group: group.and_then(|number| u32::try_from(number).ok()),
        notice_minutes: settings.gpu_notice_minutes,
    }))
}
