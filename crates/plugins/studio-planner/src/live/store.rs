use std::collections::HashMap;

use serde_json::json;
use sqlx::{PgConnection, Row};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::{
    Attendance, AttendanceEntry, AttendanceMarks, AttendanceRow, AttendanceStatus,
    AttendanceUpdate, ClassSummary, GpuNow, LiveClass, LiveCounts, LiveMessage, LiveStudent,
    LiveTurnView, MAX_EXTRA_MINUTES, MAX_MESSAGE_CHARS, RowAction, RowSeen, RowsOutcome,
    RowsRequest, Seat, StuckRule, StudentFacts, auto_attendance, free_slots, status,
};
use crate::contract::{Kind, State, TurnState};
use crate::directory::{Activity, Person, Window};
use crate::error::PlannerError;
use crate::seats::store::{event, lock_seats};
use crate::service::{Actor, Ctx, Stored, audit, stored};

fn forbidden() -> PlannerError {
    PlannerError::Forbidden(
        "Only a mentor who teaches this batch can run its live class.".to_owned(),
    )
}

pub(crate) async fn class_of(ctx: Ctx<'_>, actor: Actor, id: Uuid) -> Result<Stored, PlannerError> {
    let current = stored(ctx, id).await?;
    if current.reservation.kind != Kind::Lab {
        return Err(PlannerError::NotFound(
            "A live class is run only for a booked lab.".to_owned(),
        ));
    }
    let teaches = match current.reservation.cohort_id {
        Some(cohort) => ctx.directory.teaches(ctx.pool, actor.id, cohort).await?,
        None => false,
    };
    if !teaches && current.requested_by != actor.id {
        return Err(forbidden());
    }
    Ok(current)
}

fn running(current: &Stored, now: OffsetDateTime) -> bool {
    current.reservation.state == State::Confirmed
        && current.reservation.starts_at <= now
        && now < current.reservation.ends_at
}

fn require_running(current: &Stored, now: OffsetDateTime) -> Result<(), PlannerError> {
    if running(current, now) {
        Ok(())
    } else {
        Err(PlannerError::Conflict(
            "This lab is not running now, so its seats cannot change.".to_owned(),
        ))
    }
}

fn turn_state(text: &str) -> Result<TurnState, PlannerError> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| PlannerError::Invalid(format!("unknown turn state {text}")))
}

fn unsigned(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

pub async fn my_classes(
    ctx: Ctx<'_>,
    actor: Actor,
    now: OffsetDateTime,
) -> Result<Vec<ClassSummary>, PlannerError> {
    let rows = sqlx::query(
        "SELECT id, title, cohort_id, requested_by, starts_at, ends_at FROM planner_reservations
         WHERE kind = 'lab' AND state IN ('confirmed', 'finished')
           AND ends_at > $1 AND starts_at < $2
         ORDER BY starts_at, id",
    )
    .bind(now - Duration::days(7))
    .bind(now + Duration::days(14))
    .fetch_all(ctx.pool)
    .await?;
    let mut taught: HashMap<Uuid, bool> = HashMap::new();
    let mut classes = Vec::new();
    for row in &rows {
        let cohort: Option<Uuid> = row.try_get("cohort_id")?;
        let requested_by: Uuid = row.try_get("requested_by")?;
        let teaches = match cohort {
            Some(cohort) => {
                if let Some(known) = taught.get(&cohort) {
                    *known
                } else {
                    let found = ctx.directory.teaches(ctx.pool, actor.id, cohort).await?;
                    taught.insert(cohort, found);
                    found
                }
            }
            None => false,
        };
        if !teaches && requested_by != actor.id {
            continue;
        }
        let starts_at: OffsetDateTime = row.try_get("starts_at")?;
        let ends_at: OffsetDateTime = row.try_get("ends_at")?;
        classes.push(ClassSummary {
            reservation_id: row.try_get("id")?,
            title: row.try_get("title")?,
            cohort_id: cohort,
            starts_at,
            ends_at,
            running: starts_at <= now && now < ends_at,
        });
    }
    Ok(classes)
}

struct TurnRow {
    id: Uuid,
    user: Uuid,
    state: TurnState,
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
    joined_at: Option<OffsetDateTime>,
    last_seen_at: Option<OffsetDateTime>,
}

async fn turn_rows(ctx: Ctx<'_>, id: Uuid) -> Result<Vec<TurnRow>, PlannerError> {
    let rows = sqlx::query(
        "SELECT t.id, t.user_id, t.state::text AS state, t.starts_at, t.ends_at, p.joined_at, p.last_seen_at
         FROM planner_turns t LEFT JOIN planner_seat_presence p ON p.turn_id = t.id
         WHERE t.reservation_id = $1 AND t.user_id IS NOT NULL
         ORDER BY t.starts_at, t.share_id, t.slot",
    )
    .bind(id)
    .fetch_all(ctx.pool)
    .await?;
    rows.iter()
        .map(|row| {
            let state: String = row.try_get("state")?;
            Ok(TurnRow {
                id: row.try_get("id")?,
                user: row.try_get("user_id")?,
                state: turn_state(&state)?,
                starts_at: row.try_get("starts_at")?,
                ends_at: row.try_get("ends_at")?,
                joined_at: row.try_get("joined_at")?,
                last_seen_at: row.try_get("last_seen_at")?,
            })
        })
        .collect()
}

async fn members(ctx: Ctx<'_>, current: &Stored) -> Result<Vec<Uuid>, PlannerError> {
    let mut people: Vec<Uuid> = match current.reservation.cohort_id {
        Some(cohort) => ctx.directory.batch(ctx.pool, cohort).await?.students,
        None => Vec::new(),
    };
    let extra: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM planner_group_members WHERE reservation_id = $1
         UNION SELECT user_id FROM planner_turns WHERE reservation_id = $1 AND user_id IS NOT NULL",
    )
    .bind(current.reservation.id)
    .fetch_all(ctx.pool)
    .await?;
    for person in extra {
        if !people.contains(&person) {
            people.push(person);
        }
    }
    Ok(people)
}

struct Presence {
    joined_at: OffsetDateTime,
    last_seen_at: OffsetDateTime,
    seen_seconds: u32,
}

async fn presence(ctx: Ctx<'_>, id: Uuid) -> Result<HashMap<Uuid, Presence>, PlannerError> {
    let rows = sqlx::query(
        "SELECT user_id, joined_at, last_seen_at, seen_seconds FROM planner_lab_presence WHERE reservation_id = $1",
    )
    .bind(id)
    .fetch_all(ctx.pool)
    .await?;
    let mut found = HashMap::new();
    for row in &rows {
        found.insert(
            row.try_get("user_id")?,
            Presence {
                joined_at: row.try_get("joined_at")?,
                last_seen_at: row.try_get("last_seen_at")?,
                seen_seconds: unsigned(row.try_get("seen_seconds")?),
            },
        );
    }
    Ok(found)
}

async fn waiting(ctx: Ctx<'_>, id: Uuid) -> Result<Vec<Uuid>, PlannerError> {
    Ok(sqlx::query_scalar(
        "SELECT user_id FROM planner_seat_waiting WHERE reservation_id = $1 ORDER BY since, user_id",
    )
    .bind(id)
    .fetch_all(ctx.pool)
    .await?)
}

struct Gathered {
    people: Vec<Person>,
    facts: HashMap<Uuid, StudentFacts>,
    seen_seconds: HashMap<Uuid, u32>,
    turns: Vec<TurnRow>,
}

async fn gather(
    ctx: Ctx<'_>,
    current: &Stored,
    now: OffsetDateTime,
    rule: StuckRule,
) -> Result<Gathered, PlannerError> {
    let id = current.reservation.id;
    let everyone = members(ctx, current).await?;
    let people = match current.reservation.cohort_id {
        Some(cohort) => ctx.directory.people(ctx.pool, cohort, &everyone).await?,
        None => Vec::new(),
    };
    let until = now.min(current.reservation.ends_at);
    let activity: Vec<Activity> = match current.lab {
        Some((lab, _)) if until > current.reservation.starts_at => {
            ctx.directory
                .activity(
                    ctx.pool,
                    lab,
                    &everyone,
                    Window {
                        since: current.reservation.starts_at,
                        until,
                        recent_since: now
                            - Duration::minutes(i64::from(rule.failure_window_minutes)),
                    },
                )
                .await?
        }
        _ => Vec::new(),
    };
    let presence = presence(ctx, id).await?;
    let waiting = waiting(ctx, id).await?;
    let turns = turn_rows(ctx, id).await?;
    let mut facts = HashMap::new();
    let mut seen_seconds = HashMap::new();
    for person in &everyone {
        let lab = presence
            .get(person)
            .filter(|seen| seen.joined_at < current.reservation.ends_at);
        let seat_joined = turns
            .iter()
            .filter(|turn| turn.user == *person)
            .filter_map(|turn| turn.joined_at)
            .filter(|joined| *joined < until)
            .min();
        let gpu_now = turns
            .iter()
            .find(|turn| {
                turn.user == *person
                    && turn.state == TurnState::Active
                    && turn.starts_at <= now
                    && now < turn.ends_at
            })
            .map(|turn| GpuNow {
                joined_at: turn.joined_at,
                last_seen_at: turn.last_seen_at,
            });
        facts.insert(
            *person,
            StudentFacts {
                lab_joined_at: lab.map(|seen| seen.joined_at).or(seat_joined),
                lab_last_seen_at: lab.map(|seen| seen.last_seen_at.min(until)),
                gpu_now,
                waiting: waiting.contains(person),
                activity: activity.iter().find(|found| found.user == *person).copied(),
            },
        );
        seen_seconds.insert(*person, lab.map_or(0, |seen| seen.seen_seconds));
    }
    Ok(Gathered {
        people,
        facts,
        seen_seconds,
        turns,
    })
}

fn shown_turn(turns: &[TurnRow], person: Uuid, now: OffsetDateTime) -> Option<LiveTurnView> {
    let mine = || turns.iter().filter(move |turn| turn.user == person);
    mine()
        .find(|turn| turn.state.holds_seat() && turn.starts_at <= now && now < turn.ends_at)
        .or_else(|| {
            mine()
                .filter(|turn| turn.state.holds_seat() && turn.starts_at > now)
                .min_by_key(|turn| turn.starts_at)
        })
        .or_else(|| mine().max_by_key(|turn| turn.ends_at))
        .map(|turn| LiveTurnView {
            id: turn.id,
            state: turn.state,
            starts_at: turn.starts_at,
            ends_at: turn.ends_at,
        })
}

pub async fn live(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<LiveClass, PlannerError> {
    let current = marker_of(ctx, actor, id).await?;
    let rule = StuckRule::of(&crate::service::settings(ctx).await?);
    let gathered = gather(ctx, &current, now, rule).await?;
    let students: Vec<LiveStudent> = gathered
        .people
        .iter()
        .map(|person| {
            let facts = gathered.facts.get(&person.id).copied().unwrap_or_default();
            LiveStudent {
                user_id: person.id,
                name: person.name.clone(),
                roll_number: person.roll_number.clone(),
                status: status(&facts, now, rule),
                waiting: facts.waiting,
                turn: shown_turn(&gathered.turns, person.id, now),
                last_active_at: facts.last_active_at(),
                checks_run: facts.activity.map_or(0, |activity| activity.checks_run),
                failed_recently: facts
                    .activity
                    .map_or(0, |activity| activity.failed_recently),
                submitted: facts.submitted(),
                gpu_minutes: facts.activity.map_or(0, |activity| activity.gpu_minutes),
            }
        })
        .collect();
    let messages = messages_where(ctx, "m.reservation_id = $1", id, None).await?;
    Ok(LiveClass {
        reservation_id: id,
        title: current.reservation.title.clone(),
        lab_id: current.lab.map(|(lab, _)| lab),
        cohort_id: current.reservation.cohort_id,
        starts_at: current.reservation.starts_at,
        ends_at: current.reservation.ends_at,
        running: running(&current, now),
        stuck_minutes: rule.idle_minutes,
        counts: LiveCounts::of(&students),
        students,
        messages,
    })
}

async fn messages_where(
    ctx: Ctx<'_>,
    filter: &str,
    value: Uuid,
    lab: Option<Uuid>,
) -> Result<Vec<LiveMessage>, PlannerError> {
    let rows = sqlx::query(&format!(
        "SELECT m.id, m.reservation_id, m.student_id, m.sender_id, r.title, m.body, m.sent_at
         FROM planner_live_messages m JOIN planner_reservations r ON r.id = m.reservation_id
         WHERE {filter} AND ($2::uuid IS NULL OR r.lab_id = $2) ORDER BY m.sent_at DESC, m.id LIMIT 50"
    ))
    .bind(value)
    .bind(lab)
    .fetch_all(ctx.pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(LiveMessage {
                id: row.try_get("id")?,
                reservation_id: row.try_get("reservation_id")?,
                student_id: row.try_get("student_id")?,
                sender_id: row.try_get("sender_id")?,
                title: row.try_get("title")?,
                body: row.try_get("body")?,
                sent_at: row.try_get("sent_at")?,
            })
        })
        .collect()
}

pub async fn messages_for(
    ctx: Ctx<'_>,
    student: Uuid,
    lab: Option<Uuid>,
) -> Result<Vec<LiveMessage>, PlannerError> {
    messages_where(ctx, "m.student_id = $1", student, lab).await
}

async fn record_action(
    connection: &mut PgConnection,
    reservation: Uuid,
    actor: Uuid,
    kind: &str,
    detail: serde_json::Value,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    sqlx::query(
        "INSERT INTO planner_live_actions (id, reservation_id, actor_id, kind, detail, at) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::now_v7())
    .bind(reservation)
    .bind(actor)
    .bind(kind)
    .bind(&detail)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    audit(
        connection,
        actor,
        &format!("/api/planner/reservations/{reservation}/live"),
        &format!("live class {kind}: {detail}"),
        now,
    )
    .await
}

async fn require_student(
    ctx: Ctx<'_>,
    current: &Stored,
    student: Uuid,
) -> Result<(), PlannerError> {
    if members(ctx, current).await?.contains(&student) {
        Ok(())
    } else {
        Err(PlannerError::Invalid(
            "That student is not in this lab's batch.".to_owned(),
        ))
    }
}

pub async fn send_message(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    student: Uuid,
    body: &str,
    now: OffsetDateTime,
) -> Result<LiveMessage, PlannerError> {
    let current = class_of(ctx, actor, id).await?;
    let body = body.trim();
    if body.is_empty() || body.chars().count() > MAX_MESSAGE_CHARS {
        return Err(PlannerError::Invalid(format!(
            "Write a message of 1 to {MAX_MESSAGE_CHARS} characters."
        )));
    }
    require_student(ctx, &current, student).await?;
    let message = Uuid::now_v7();
    let mut work = ctx.pool.begin().await?;
    sqlx::query(
        "INSERT INTO planner_live_messages (id, reservation_id, student_id, sender_id, body, sent_at) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(message)
    .bind(id)
    .bind(student)
    .bind(actor.id)
    .bind(body)
    .bind(now)
    .execute(&mut *work)
    .await?;
    record_action(
        &mut work,
        id,
        actor.id,
        "message",
        json!({ "student": student, "message": message }),
        now,
    )
    .await?;
    work.commit().await?;
    Ok(LiveMessage {
        id: message,
        reservation_id: id,
        student_id: student,
        sender_id: actor.id,
        title: current.reservation.title,
        body: body.to_owned(),
        sent_at: now,
    })
}

struct HeldTurn {
    id: Uuid,
    share: String,
    slot: i16,
    state: TurnState,
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
}

async fn held_group(
    connection: &mut PgConnection,
    reservation: Uuid,
    student: Uuid,
    now: OffsetDateTime,
) -> Result<Vec<HeldTurn>, PlannerError> {
    let rows = sqlx::query(
        "SELECT id, share_id, slot, state::text AS state, starts_at, ends_at FROM planner_turns
         WHERE reservation_id = $1 AND user_id = $2 AND state IN ('planned', 'notified', 'active') AND ends_at > $3
         ORDER BY starts_at, share_id, slot",
    )
    .bind(reservation)
    .bind(student)
    .bind(now)
    .fetch_all(&mut *connection)
    .await?;
    let turns = rows
        .iter()
        .map(|row| {
            let state: String = row.try_get("state")?;
            Ok(HeldTurn {
                id: row.try_get("id")?,
                share: row.try_get("share_id")?,
                slot: row.try_get("slot")?,
                state: turn_state(&state)?,
                starts_at: row.try_get("starts_at")?,
                ends_at: row.try_get("ends_at")?,
            })
        })
        .collect::<Result<Vec<_>, PlannerError>>()?;
    let Some(first) = turns.first().map(|turn| turn.starts_at) else {
        return Ok(Vec::new());
    };
    Ok(turns
        .into_iter()
        .filter(|turn| turn.starts_at == first)
        .collect())
}

pub async fn swap(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    first: Uuid,
    second: Uuid,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    let current = class_of(ctx, actor, id).await?;
    if current.reservation.state != State::Confirmed || now >= current.reservation.ends_at {
        return Err(PlannerError::Conflict(
            "Turns can be swapped only before the lab ends.".to_owned(),
        ));
    }
    if first == second {
        return Err(PlannerError::Invalid(
            "Choose two different students.".to_owned(),
        ));
    }
    require_student(ctx, &current, first).await?;
    require_student(ctx, &current, second).await?;
    let mut work = ctx.pool.begin().await?;
    lock_seats(&mut work).await?;
    let mine = held_group(&mut work, id, first, now).await?;
    let theirs = held_group(&mut work, id, second, now).await?;
    if mine.is_empty() || theirs.is_empty() {
        return Err(PlannerError::Conflict(
            "Both students need a GPU turn still to come to swap them.".to_owned(),
        ));
    }
    if mine
        .iter()
        .chain(theirs.iter())
        .any(|turn| turn.state == TurnState::Active)
    {
        return Err(PlannerError::Conflict(
            "A turn that has started cannot be swapped; extend it or give spare minutes instead."
                .to_owned(),
        ));
    }
    let mine_ids: Vec<Uuid> = mine.iter().map(|turn| turn.id).collect();
    let theirs_ids: Vec<Uuid> = theirs.iter().map(|turn| turn.id).collect();
    sqlx::query(
        "UPDATE planner_turns SET user_id = CASE WHEN id = ANY($1) THEN $4 ELSE $3 END, updated_at = $5
         WHERE id = ANY($1) OR id = ANY($2)",
    )
    .bind(&mine_ids)
    .bind(&theirs_ids)
    .bind(first)
    .bind(second)
    .bind(now)
    .execute(&mut *work)
    .await?;
    let double: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM planner_turns x
         WHERE x.user_id IN ($1, $2) AND x.state IN ('planned', 'notified', 'active')
           AND (SELECT COUNT(*) FROM planner_turns y
                WHERE y.user_id = x.user_id AND y.state IN ('planned', 'notified', 'active')
                  AND y.starts_at <= x.starts_at AND y.ends_at > x.starts_at) > $3)",
    )
    .bind(first)
    .bind(second)
    .bind(i64::from(current.reservation.slots_per_student.max(1)))
    .fetch_one(&mut *work)
    .await?;
    if double {
        return Err(PlannerError::Conflict(
            "That swap would give a student two GPU turns at once.".to_owned(),
        ));
    }
    for (turn, from, to) in mine
        .iter()
        .map(|turn| (turn.id, first, second))
        .chain(theirs.iter().map(|turn| (turn.id, second, first)))
    {
        event(
            &mut work,
            turn,
            "swapped",
            Some(actor.id),
            json!({ "from": from, "to": to }),
            now,
        )
        .await?;
    }
    record_action(
        &mut work,
        id,
        actor.id,
        "swap",
        json!({ "first": first, "second": second }),
        now,
    )
    .await?;
    work.commit().await?;
    Ok(())
}

async fn taken_seats(
    connection: &mut PgConnection,
    shares: &[String],
    from: OffsetDateTime,
    to: OffsetDateTime,
    except: &[Uuid],
) -> Result<Vec<Seat>, PlannerError> {
    let rows = sqlx::query(
        "SELECT share_id, slot, starts_at, ends_at FROM planner_turns
         WHERE share_id = ANY($1) AND state IN ('planned', 'notified', 'active')
           AND tstzrange(starts_at, ends_at) && tstzrange($2, $3) AND NOT (id = ANY($4))",
    )
    .bind(shares)
    .bind(from)
    .bind(to)
    .bind(except)
    .fetch_all(&mut *connection)
    .await?;
    rows.iter()
        .map(|row| {
            let share: String = row.try_get("share_id")?;
            Ok(Seat {
                share: shares.iter().position(|known| *known == share).unwrap_or(0),
                slot: row.try_get("slot")?,
                starts_at: row.try_get("starts_at")?,
                ends_at: row.try_get("ends_at")?,
            })
        })
        .collect()
}

async fn own_overlap(
    connection: &mut PgConnection,
    student: Uuid,
    from: OffsetDateTime,
    to: OffsetDateTime,
    except: &[Uuid],
) -> Result<bool, PlannerError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM planner_turns WHERE user_id = $1
           AND state IN ('planned', 'notified', 'active')
           AND tstzrange(starts_at, ends_at) && tstzrange($2, $3) AND NOT (id = ANY($4)))",
    )
    .bind(student)
    .bind(from)
    .bind(to)
    .bind(except)
    .fetch_one(&mut *connection)
    .await?)
}

fn check_minutes(minutes: u32) -> Result<Duration, PlannerError> {
    if minutes == 0 || minutes > MAX_EXTRA_MINUTES {
        return Err(PlannerError::Invalid(format!(
            "Give between 1 and {MAX_EXTRA_MINUTES} minutes."
        )));
    }
    Ok(Duration::minutes(i64::from(minutes)))
}

pub async fn extend(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    student: Uuid,
    minutes: u32,
    now: OffsetDateTime,
) -> Result<OffsetDateTime, PlannerError> {
    let current = class_of(ctx, actor, id).await?;
    require_running(&current, now)?;
    let extra = check_minutes(minutes)?;
    let mut work = ctx.pool.begin().await?;
    lock_seats(&mut work).await?;
    let group = held_group(&mut work, id, student, now).await?;
    let Some(first) = group.first() else {
        return Err(PlannerError::Conflict(
            "This student holds no GPU turn to extend; give spare minutes instead.".to_owned(),
        ));
    };
    let old_end = first.ends_at;
    let new_end = old_end + extra;
    if new_end > current.reservation.ends_at {
        return Err(PlannerError::Conflict(
            "The lab ends before that; a turn cannot run past the lab.".to_owned(),
        ));
    }
    let shares: Vec<String> = group.iter().map(|turn| turn.share.clone()).collect();
    let ids: Vec<Uuid> = group.iter().map(|turn| turn.id).collect();
    let taken = taken_seats(&mut work, &shares, old_end, new_end, &ids).await?;
    let displaced = group.iter().any(|turn| {
        let share = shares
            .iter()
            .position(|known| *known == turn.share)
            .unwrap_or(0);
        !free_slots(&taken, share, old_end, new_end).contains(&turn.slot)
    });
    if displaced {
        return Err(PlannerError::Conflict(
            "Another student's turn follows on this seat; extending would displace it.".to_owned(),
        ));
    }
    if own_overlap(&mut work, student, old_end, new_end, &ids).await? {
        return Err(PlannerError::Conflict(
            "This student has another GPU turn in that time; extending would give them two seats."
                .to_owned(),
        ));
    }
    sqlx::query("UPDATE planner_turns SET ends_at = $2, updated_at = $3 WHERE id = ANY($1)")
        .bind(&ids)
        .bind(new_end)
        .bind(now)
        .execute(&mut *work)
        .await?;
    for turn in &ids {
        event(
            &mut work,
            *turn,
            "extended",
            Some(actor.id),
            json!({ "minutes": minutes, "from": old_end, "to": new_end }),
            now,
        )
        .await?;
    }
    record_action(
        &mut work,
        id,
        actor.id,
        "extend",
        json!({ "student": student, "minutes": minutes }),
        now,
    )
    .await?;
    work.commit().await?;
    Ok(new_end)
}

pub async fn spare(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    student: Uuid,
    minutes: u32,
    now: OffsetDateTime,
) -> Result<OffsetDateTime, PlannerError> {
    let current = class_of(ctx, actor, id).await?;
    require_running(&current, now)?;
    let extra = check_minutes(minutes)?;
    require_student(ctx, &current, student).await?;
    let ends = (now + extra).min(current.reservation.ends_at);
    let mut work = ctx.pool.begin().await?;
    lock_seats(&mut work).await?;
    let still: Option<bool> = sqlx::query_scalar(
        "SELECT state = 'confirmed' AND starts_at <= $2 AND ends_at > $2 FROM planner_reservations WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .bind(now)
    .fetch_optional(&mut *work)
    .await?;
    if still != Some(true) {
        return Err(PlannerError::Conflict(
            "This lab is not running now, so its seats cannot change.".to_owned(),
        ));
    }
    if own_overlap(&mut work, student, now, ends, &[]).await? {
        return Err(PlannerError::Conflict(
            "This student already has a GPU turn in that time; extend it instead.".to_owned(),
        ));
    }
    let shares: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT share_id FROM planner_turns WHERE reservation_id = $1 ORDER BY share_id",
    )
    .bind(id)
    .fetch_all(&mut *work)
    .await?;
    let taken = taken_seats(&mut work, &shares, now, ends, &[]).await?;
    let wanted = usize::from(current.reservation.slots_per_student.max(1));
    let found = shares.iter().enumerate().find_map(|(index, share)| {
        let free = free_slots(&taken, index, now, ends);
        (free.len() >= wanted).then(|| (share.clone(), free[..wanted].to_vec()))
    });
    let Some((share, slots)) = found else {
        return Err(PlannerError::Conflict(
            "No GPU seat of this lab is free for that long right now.".to_owned(),
        ));
    };
    let mut first = None;
    for slot in slots {
        let turn = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO planner_turns (id, reservation_id, user_id, share_id, slot, starts_at, ends_at, state)
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'active')",
        )
        .bind(turn)
        .bind(id)
        .bind(student)
        .bind(&share)
        .bind(slot)
        .bind(now)
        .bind(ends)
        .execute(&mut *work)
        .await?;
        event(
            &mut work,
            turn,
            "reassigned",
            Some(actor.id),
            json!({ "to": student, "spare_minutes": minutes }),
            now,
        )
        .await?;
        first.get_or_insert(turn);
    }
    sqlx::query("DELETE FROM planner_seat_waiting WHERE reservation_id = $1 AND user_id = $2")
        .bind(id)
        .bind(student)
        .execute(&mut *work)
        .await?;
    record_action(
        &mut work,
        id,
        actor.id,
        "spare_minutes",
        json!({ "student": student, "minutes": minutes, "turn": first }),
        now,
    )
    .await?;
    work.commit().await?;
    Ok(ends)
}

pub async fn attendance(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<Attendance, PlannerError> {
    let current = marker_of(ctx, actor, id).await?;
    refresh_attendance(ctx, &current, now).await?;
    read_attendance(ctx, &current).await
}

async fn refresh_attendance(
    ctx: Ctx<'_>,
    current: &Stored,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    let gathered = gather(ctx, current, now, StuckRule::default()).await?;
    let mut work = ctx.pool.begin().await?;
    let mut people: Vec<&Person> = gathered.people.iter().collect();
    people.sort_by_key(|person| person.id);
    for person in people {
        let facts = gathered.facts.get(&person.id).copied().unwrap_or_default();
        let seen = gathered.seen_seconds.get(&person.id).copied().unwrap_or(0);
        let auto = auto_attendance(&facts, seen);
        sqlx::query(
            "INSERT INTO planner_attendance (reservation_id, user_id, auto_present, auto_completed, present, completed,
                joined_at, cpu_minutes, gpu_minutes, checks_run, submitted, updated_at, auto_joined)
             VALUES ($1, $2, $3, $4, $3, $4, $5, $6, $7, $8, $9, $10, $11)
             ON CONFLICT (reservation_id, user_id) DO UPDATE SET
                auto_present = EXCLUDED.auto_present, auto_completed = EXCLUDED.auto_completed,
                auto_joined = EXCLUDED.auto_joined,
                present = CASE WHEN planner_attendance.corrected_by IS NULL AND planner_attendance.confirmed_at IS NULL
                               THEN EXCLUDED.present ELSE planner_attendance.present END,
                completed = CASE WHEN planner_attendance.corrected_by IS NULL AND planner_attendance.confirmed_at IS NULL
                                 THEN EXCLUDED.completed ELSE planner_attendance.completed END,
                joined_at = EXCLUDED.joined_at, cpu_minutes = EXCLUDED.cpu_minutes, gpu_minutes = EXCLUDED.gpu_minutes,
                checks_run = EXCLUDED.checks_run, submitted = EXCLUDED.submitted, updated_at = EXCLUDED.updated_at
             WHERE planner_attendance.confirmed_at IS NULL AND planner_attendance.finalised_at IS NULL",
        )
        .bind(current.reservation.id)
        .bind(person.id)
        .bind(auto.present)
        .bind(auto.completed)
        .bind(facts.lab_joined_at)
        .bind(signed(auto.cpu_minutes))
        .bind(signed(auto.gpu_minutes))
        .bind(signed(auto.checks_run))
        .bind(auto.submitted)
        .bind(now)
        .bind(facts.joined_lab())
        .execute(&mut *work)
        .await?;
    }
    work.commit().await?;
    Ok(())
}

async fn decider_names(
    ctx: Ctx<'_>,
    rows: &[sqlx::postgres::PgRow],
) -> Result<HashMap<Uuid, String>, PlannerError> {
    let deciders: Vec<Uuid> = rows
        .iter()
        .flat_map(|row| {
            [
                row.try_get::<Option<Uuid>, _>("corrected_by")
                    .ok()
                    .flatten(),
                row.try_get::<Option<Uuid>, _>("confirmed_by")
                    .ok()
                    .flatten(),
            ]
        })
        .flatten()
        .collect();
    Ok(ctx
        .directory
        .names(ctx.pool, &deciders)
        .await?
        .into_iter()
        .collect())
}

async fn read_attendance(ctx: Ctx<'_>, current: &Stored) -> Result<Attendance, PlannerError> {
    let id = current.reservation.id;
    let rows = sqlx::query(
        "SELECT user_id, auto_present, auto_completed, auto_joined, present, completed, cpu_minutes, gpu_minutes,
                checks_run, submitted, note, corrected_by, confirmed_by, confirmed_at, finalised_at
         FROM planner_attendance WHERE reservation_id = $1",
    )
    .bind(id)
    .fetch_all(ctx.pool)
    .await?;
    let users: Vec<Uuid> = rows
        .iter()
        .map(|row| row.try_get("user_id"))
        .collect::<Result<_, _>>()?;
    let people = match current.reservation.cohort_id {
        Some(cohort) => ctx.directory.people(ctx.pool, cohort, &users).await?,
        None => Vec::new(),
    };
    let names = decider_names(ctx, &rows).await?;
    let mut confirmed_at: Option<OffsetDateTime> = None;
    let mut confirmed_by = None;
    let mut every_confirmed = true;
    let mut finalised_at = None;
    let mut shown = Vec::with_capacity(people.len());
    for person in &people {
        let Some(row) = rows
            .iter()
            .find(|row| row.try_get::<Uuid, _>("user_id").ok() == Some(person.id))
        else {
            continue;
        };
        let at: Option<OffsetDateTime> = row.try_get("confirmed_at")?;
        let row_confirmed_by: Option<Uuid> = row.try_get("confirmed_by")?;
        match at {
            Some(when) if confirmed_at.is_none_or(|latest| latest <= when) => {
                confirmed_at = Some(when);
                confirmed_by = row_confirmed_by;
            }
            Some(_) => {}
            None => every_confirmed = false,
        }
        let corrected: Option<Uuid> = row.try_get("corrected_by")?;
        let done: Option<OffsetDateTime> = row.try_get("finalised_at")?;
        finalised_at = finalised_at.or(done);
        let auto_present: bool = row.try_get("auto_present")?;
        let auto_completed: bool = row.try_get("auto_completed")?;
        let auto_joined: bool = row.try_get("auto_joined")?;
        let present: bool = row.try_get("present")?;
        let completed: bool = row.try_get("completed")?;
        let joined = auto_joined || present || completed;
        shown.push(AttendanceRow {
            user_id: person.id,
            name: person.name.clone(),
            roll_number: person.roll_number.clone(),
            auto: AttendanceMarks {
                present: auto_present,
                completed: auto_completed,
            },
            auto_status: AttendanceStatus::of(auto_joined, auto_present, auto_completed),
            status: AttendanceStatus::of(joined, present, completed),
            present,
            completed,
            cpu_minutes: unsigned(row.try_get("cpu_minutes")?),
            gpu_minutes: unsigned(row.try_get("gpu_minutes")?),
            checks_run: unsigned(row.try_get("checks_run")?),
            submitted: row.try_get("submitted")?,
            note: row.try_get("note")?,
            corrected_by: corrected,
            corrected_by_name: corrected.and_then(|user| names.get(&user).cloned()),
            confirmed_by: at.and(row_confirmed_by),
            confirmed_by_name: at
                .and(row_confirmed_by)
                .and_then(|user| names.get(&user).cloned()),
            confirmed_at: at,
        });
    }
    let whole = every_confirmed && !shown.is_empty();
    Ok(Attendance {
        reservation_id: id,
        title: current.reservation.title.clone(),
        confirmed_at: confirmed_at.filter(|_| whole),
        confirmed_by: confirmed_by.filter(|_| whole),
        finalised_at,
        rows: shown,
    })
}

async fn save_entry(
    work: &mut PgConnection,
    actor: Actor,
    current: &Stored,
    entry: &AttendanceEntry,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    let id = current.reservation.id;
    let before: Option<(bool, bool, bool, bool, bool, Option<Uuid>)> = sqlx::query_as(
        "SELECT auto_joined, auto_present, auto_completed, present, completed, corrected_by FROM planner_attendance
         WHERE reservation_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(entry.user_id)
    .fetch_optional(&mut *work)
    .await?;
    let Some((joined, auto_present, auto_completed, present, completed, corrected_by)) = before
    else {
        return Err(PlannerError::Invalid(
            "That student is not in this lab's batch.".to_owned(),
        ));
    };
    let seen = entry.auto_seen.unwrap_or(AttendanceMarks {
        present: auto_present,
        completed: auto_completed,
    });
    let correction =
        entry.confirmed || (entry.present, entry.completed) != (seen.present, seen.completed);
    let after = if correction {
        (entry.present, entry.completed)
    } else if corrected_by.is_some() {
        (present, completed)
    } else {
        (auto_present, auto_completed)
    };
    if (present, completed) != after {
        let was = AttendanceStatus::of(joined, present, completed);
        let now_is = AttendanceStatus::of(joined, after.0, after.1);
        correction_audit(
            &mut *work,
            actor.id,
            entry.user_id,
            &format!("/api/planner/reservations/{id}/attendance"),
            &format!(
                "Corrected attendance for {}: {} → {}",
                current
                    .reservation
                    .title
                    .chars()
                    .take(200)
                    .collect::<String>(),
                was.label(),
                now_is.label()
            ),
            now,
        )
        .await?;
    }
    let changed = sqlx::query(
        "UPDATE planner_attendance SET present = $3, completed = $4, note = $5,
            corrected_by = $6,
            updated_at = $7
         WHERE reservation_id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(entry.user_id)
    .bind(after.0)
    .bind(after.1)
    .bind(entry.note.trim())
    .bind(if correction {
        Some(actor.id)
    } else {
        corrected_by
    })
    .bind(now)
    .execute(&mut *work)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(PlannerError::Invalid(
            "That student is not in this lab's batch.".to_owned(),
        ));
    }
    Ok(())
}

pub async fn save_attendance(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    update: &AttendanceUpdate,
    now: OffsetDateTime,
) -> Result<Attendance, PlannerError> {
    let current = marker_of(ctx, actor, id).await?;
    if update.confirm && now < current.reservation.starts_at {
        return Err(PlannerError::Conflict(
            "Attendance can be confirmed once the lab has started.".to_owned(),
        ));
    }
    if update
        .entries
        .iter()
        .any(|entry| entry.note.chars().count() > 500)
    {
        return Err(PlannerError::Invalid(
            "Keep each note to 500 characters.".to_owned(),
        ));
    }
    refresh_attendance(ctx, &current, now).await?;
    let mut work = ctx.pool.begin().await?;
    let mut entries: Vec<_> = update.entries.iter().collect();
    entries.sort_by_key(|entry| entry.user_id);
    for entry in entries {
        save_entry(&mut work, actor, &current, entry, now).await?;
    }
    if update.confirm {
        sqlx::query(
            "UPDATE planner_attendance SET confirmed_by = $2, confirmed_at = $3, updated_at = $3 WHERE reservation_id = $1",
        )
        .bind(id)
        .bind(actor.id)
        .bind(now)
        .execute(&mut *work)
        .await?;
        record_action(
            &mut work,
            id,
            actor.id,
            "attendance_confirmed",
            json!({ "entries": update.entries.len() }),
            now,
        )
        .await?;
    }
    work.commit().await?;
    read_attendance(ctx, &current).await
}

async fn marker_of(ctx: Ctx<'_>, actor: Actor, id: Uuid) -> Result<Stored, PlannerError> {
    if !actor.manager {
        return class_of(ctx, actor, id).await;
    }
    let current = stored(ctx, id).await?;
    if current.reservation.kind != Kind::Lab {
        return Err(PlannerError::NotFound(
            "A live class is run only for a booked lab.".to_owned(),
        ));
    }
    Ok(current)
}

type RowNow = (
    bool,
    bool,
    bool,
    bool,
    bool,
    Option<Uuid>,
    Option<OffsetDateTime>,
    Option<Uuid>,
    Option<OffsetDateTime>,
);

fn final_row() -> PlannerError {
    PlannerError::Conflict(
        "Attendance is final, so a row cannot go back to automatic; confirm or mark it instead."
            .to_owned(),
    )
}

async fn mark_row(
    work: &mut PgConnection,
    actor: Actor,
    current: &Stored,
    action: RowAction,
    row: &RowSeen,
    now: OffsetDateTime,
) -> Result<bool, PlannerError> {
    let id = current.reservation.id;
    let title: String = current.reservation.title.chars().take(200).collect();
    let before: Option<RowNow> = sqlx::query_as(
        "SELECT auto_joined, auto_present, auto_completed, present, completed, corrected_by, confirmed_at,
                confirmed_by, finalised_at
         FROM planner_attendance WHERE reservation_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(row.user_id)
    .fetch_optional(&mut *work)
    .await?;
    let Some((
        joined,
        auto_present,
        auto_completed,
        present,
        completed,
        corrected_by,
        confirmed_at,
        confirmed_by,
        finalised_at,
    )) = before
    else {
        return Err(PlannerError::Invalid(
            "That student is not in this lab's batch.".to_owned(),
        ));
    };
    if action == RowAction::Automatic && finalised_at.is_some() {
        return Err(final_row());
    }
    let moved = corrected_by != row.corrected_by
        || (present, completed) != (row.present, row.completed)
        || confirmed_at.and(confirmed_by) != row.confirmed_by;
    if moved {
        return Ok(false);
    }
    let (after, corrector, confirmer, words) = match action {
        RowAction::Confirm => (
            (present, completed),
            corrected_by,
            Some(actor.id),
            "Confirmed",
        ),
        RowAction::Present => (
            (true, completed),
            Some(actor.id),
            confirmed_at.map(|_| actor.id),
            "Marked present",
        ),
        RowAction::Absent => (
            (false, false),
            Some(actor.id),
            confirmed_at.map(|_| actor.id),
            "Marked absent",
        ),
        RowAction::Automatic => (
            (auto_present, auto_completed),
            None,
            None,
            "Returned to automatic",
        ),
    };
    let stamp = match action {
        RowAction::Confirm => Some(now),
        RowAction::Automatic => None,
        RowAction::Present | RowAction::Absent => confirmed_at.map(|_| now),
    };
    sqlx::query(
        "UPDATE planner_attendance SET present = $3, completed = $4, corrected_by = $5,
            confirmed_by = $6, confirmed_at = $7, updated_at = $8
         WHERE reservation_id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(row.user_id)
    .bind(after.0)
    .bind(after.1)
    .bind(corrector)
    .bind(confirmer)
    .bind(stamp)
    .bind(now)
    .execute(&mut *work)
    .await?;
    correction_audit(
        &mut *work,
        actor.id,
        row.user_id,
        &format!("/api/planner/reservations/{id}/attendance/rows"),
        &format!(
            "{words} attendance for {title}: {} → {}",
            AttendanceStatus::of(joined, present, completed).label(),
            AttendanceStatus::of(joined, after.0, after.1).label()
        ),
        now,
    )
    .await?;
    Ok(true)
}

pub async fn mark_rows(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    request: &RowsRequest,
    now: OffsetDateTime,
) -> Result<RowsOutcome, PlannerError> {
    let current = marker_of(ctx, actor, id).await?;
    if request.rows.is_empty() {
        return Err(PlannerError::Invalid(
            "Choose at least one student.".to_owned(),
        ));
    }
    if request.rows.len() > 2000 {
        return Err(PlannerError::Invalid(
            "Choose at most 2000 students at once.".to_owned(),
        ));
    }
    if !matches!(
        current.reservation.state,
        State::Confirmed | State::Finished
    ) {
        return Err(PlannerError::Conflict(
            "This lab is not booked, so its attendance cannot change.".to_owned(),
        ));
    }
    if request.action != RowAction::Automatic && now < current.reservation.starts_at {
        return Err(PlannerError::Conflict(
            "Attendance can be marked once the lab has started.".to_owned(),
        ));
    }
    refresh_attendance(ctx, &current, now).await?;
    let mut seen: Vec<RowSeen> = request.rows.clone();
    seen.sort_by_key(|row| row.user_id);
    seen.dedup_by_key(|row| row.user_id);
    let mut changed = Vec::new();
    let mut kept = Vec::new();
    let mut work = ctx.pool.begin().await?;
    for row in &seen {
        if mark_row(&mut work, actor, &current, request.action, row, now).await? {
            changed.push(row.user_id);
        } else {
            kept.push(row.user_id);
        }
    }
    work.commit().await?;
    Ok(RowsOutcome {
        attendance: read_attendance(ctx, &current).await?,
        changed,
        kept,
    })
}

pub async fn mark(
    ctx: Ctx<'_>,
    id: Uuid,
    now: OffsetDateTime,
    finalise_after: Duration,
) -> Result<bool, PlannerError> {
    let current = stored(ctx, id).await?;
    if current.reservation.kind != Kind::Lab
        || current.reservation.state != State::Confirmed
        || now < current.reservation.starts_at
    {
        return Ok(false);
    }
    refresh_attendance(ctx, &current, now).await?;
    let finalise = now >= current.reservation.ends_at + finalise_after;
    let mut work = ctx.pool.begin().await?;
    if finalise {
        sqlx::query(
            "UPDATE planner_attendance SET finalised_at = $2 WHERE reservation_id = $1 AND user_id IN (
                 SELECT user_id FROM planner_attendance WHERE reservation_id = $1 AND finalised_at IS NULL
                 ORDER BY user_id FOR UPDATE)",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *work)
        .await?;
    }
    sqlx::query(
        "INSERT INTO planner_attendance_runs (reservation_id, marked_at, finalised_at) VALUES ($1, $2, $3)
         ON CONFLICT (reservation_id) DO UPDATE SET marked_at = EXCLUDED.marked_at,
            finalised_at = COALESCE(EXCLUDED.finalised_at, planner_attendance_runs.finalised_at)",
    )
    .bind(id)
    .bind(now)
    .bind(finalise.then_some(now))
    .execute(&mut *work)
    .await?;
    work.commit().await?;
    Ok(finalise)
}

const FINAL: &str = "EXISTS (SELECT 1 FROM planner_attendance_runs a
    WHERE a.reservation_id = r.id AND a.finalised_at >= r.ends_at + make_interval(mins => $1))";

fn minutes(after: Duration) -> i32 {
    i32::try_from(after.whole_minutes()).unwrap_or(i32::MAX)
}

pub async fn labs_to_mark(
    pool: &sqlx::PgPool,
    now: OffsetDateTime,
    limit: i64,
    finalise_after: Duration,
) -> Result<Vec<Uuid>, PlannerError> {
    Ok(sqlx::query_scalar(&format!(
        "SELECT r.id FROM planner_reservations r
         LEFT JOIN planner_attendance_attempts t ON t.reservation_id = r.id
         WHERE r.kind = 'lab' AND r.state = 'confirmed' AND r.starts_at <= $2
           AND NOT {FINAL}
           AND (t.failures IS NULL OR t.failures = 0
                OR t.attempted_at <= $2 - make_interval(mins => 5 * least(t.failures, 12)))
         ORDER BY t.attempted_at ASC NULLS FIRST, r.starts_at, r.id LIMIT $3"
    ))
    .bind(minutes(finalise_after))
    .bind(now)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

pub async fn record_attempt(
    pool: &sqlx::PgPool,
    id: Uuid,
    now: OffsetDateTime,
    failed: bool,
) -> Result<(), PlannerError> {
    sqlx::query(
        "INSERT INTO planner_attendance_attempts (reservation_id, attempted_at, failures)
         VALUES ($1, $2, CASE WHEN $3 THEN 1 ELSE 0 END)
         ON CONFLICT (reservation_id) DO UPDATE SET attempted_at = EXCLUDED.attempted_at,
            failures = CASE WHEN $3 THEN planner_attendance_attempts.failures + 1 ELSE 0 END",
    )
    .bind(id)
    .bind(now)
    .bind(failed)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn any_unmarked(
    pool: &sqlx::PgPool,
    finalise_after: Duration,
) -> Result<bool, PlannerError> {
    Ok(sqlx::query_scalar(&format!(
        "SELECT EXISTS (SELECT 1 FROM planner_reservations r
         WHERE r.kind = 'lab' AND r.state = 'confirmed' AND NOT {FINAL})"
    ))
    .bind(minutes(finalise_after))
    .fetch_one(pool)
    .await?)
}

async fn correction_audit(
    connection: &mut PgConnection,
    actor: Uuid,
    student: Uuid,
    path: &str,
    detail: &str,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    let id = studio_db::audit::AuditId::generate();
    studio_db::store::begin_audit(
        &mut *connection,
        &studio_db::audit::NewAuditEvent {
            id,
            request_id: "planner attendance correction",
            actor: Some(actor),
            method: "ATTENDANCE",
            path,
            plugin: Some("planner"),
            at: now,
        },
    )
    .await?;
    studio_db::store::describe_audit(&mut *connection, id, Some(student), detail).await?;
    studio_db::store::finish_audit(&mut *connection, id, 200, now).await?;
    Ok(())
}
