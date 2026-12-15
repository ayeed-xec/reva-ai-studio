use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};
use studio_db::audit::{AuditId, NewAuditEvent};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::capacity::{self, SLOTS_PER_SHARE};
use crate::contract::{
    Alternative, ApprovalMode, ApprovalRule, BlockRequest, DecideRequest, Decision, Kind,
    LabRequest, PersonalRequest, PlanPreview, Reservation, State, Turn, TurnState,
};
use crate::error::PlannerError;
use crate::plan::{self, BusyTurn, Calendar, LabInput, Outcome, PlannedTurn};
use crate::settings::{PlannerSettings, SETTINGS_NAME};

pub const MAX_REPEAT_WEEKS: u32 = 26;
pub const MAX_MINUTES: u32 = 12 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor {
    pub id: Uuid,
    pub manager: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cancelled {
    pub reservation: Reservation,
    pub emails: Vec<String>,
}

const RESERVATION_COLUMNS: &str = "id, kind::text AS kind, state::text AS state, title, cohort_id, assignment_id, user_id, starts_at, ends_at, students, gpu_minutes_needed, gpu_minutes_offered, slots_per_student, series_id, reason, requested_by, lab_id, lab_version, override";

fn enum_text<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, PlannerError> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| PlannerError::Invalid(format!("unknown value {text}")))
}

fn text_of<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn unsigned(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

struct Stored {
    reservation: Reservation,
    requested_by: Uuid,
    lab: Option<(Uuid, i32)>,
}

fn reservation_of(row: &PgRow) -> Result<Stored, PlannerError> {
    let kind: String = row.try_get("kind")?;
    let state: String = row.try_get("state")?;
    let slots: i16 = row.try_get("slots_per_student")?;
    let lab_id: Option<Uuid> = row.try_get("lab_id")?;
    let lab_version: Option<i32> = row.try_get("lab_version")?;
    Ok(Stored {
        reservation: Reservation {
            id: row.try_get("id")?,
            kind: enum_text(&kind)?,
            state: enum_text(&state)?,
            title: row.try_get("title")?,
            cohort_id: row.try_get("cohort_id")?,
            assignment_id: row.try_get("assignment_id")?,
            user_id: row.try_get("user_id")?,
            starts_at: row.try_get("starts_at")?,
            ends_at: row.try_get("ends_at")?,
            students: unsigned(row.try_get("students")?),
            gpu_minutes_needed: unsigned(row.try_get("gpu_minutes_needed")?),
            gpu_minutes_offered: unsigned(row.try_get("gpu_minutes_offered")?),
            slots_per_student: u8::try_from(slots).unwrap_or(1),
            series_id: row.try_get("series_id")?,
            reason: row.try_get("reason")?,
        },
        requested_by: row.try_get("requested_by")?,
        lab: lab_id.zip(lab_version),
    })
}

pub async fn settings(pool: &PgPool) -> Result<PlannerSettings, PlannerError> {
    let value: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM studio_settings WHERE name = $1")
            .bind(SETTINGS_NAME)
            .fetch_optional(pool)
            .await?;
    Ok(value
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

pub async fn save_settings(
    pool: &PgPool,
    actor: Actor,
    settings: &PlannerSettings,
    now: OffsetDateTime,
) -> Result<PlannerSettings, PlannerError> {
    if !settings.is_valid() {
        return Err(PlannerError::Invalid(
            "These planner settings are out of range: the threshold must be 1 to 100, margins at most 200, changeover at most 60 minutes, and shares above zero.".to_owned(),
        ));
    }
    let value =
        serde_json::to_value(settings).map_err(|error| PlannerError::Invalid(error.to_string()))?;
    let mut transaction = pool.begin().await?;
    sqlx::query(
        "INSERT INTO studio_settings (name, value, saved_at, saved_by) VALUES ($1, $2, $3, $4)
         ON CONFLICT (name) DO UPDATE SET value = EXCLUDED.value, saved_at = EXCLUDED.saved_at, saved_by = EXCLUDED.saved_by",
    )
    .bind(SETTINGS_NAME)
    .bind(value)
    .bind(now)
    .bind(actor.id)
    .execute(&mut *transaction)
    .await?;
    audit(
        &mut transaction,
        actor.id,
        "/api/planner/settings",
        "saved",
        now,
    )
    .await?;
    transaction.commit().await?;
    Ok(settings.clone())
}

pub async fn approval_rules(pool: &PgPool) -> Result<Vec<ApprovalRule>, PlannerError> {
    let rows = sqlx::query(
        "SELECT role_key, mode::text AS mode, threshold_percent FROM planner_approval_rules ORDER BY role_key",
    )
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            let mode: String = row.try_get("mode")?;
            Ok(ApprovalRule {
                role_key: row.try_get("role_key")?,
                mode: enum_text(&mode)?,
                threshold_percent: unsigned(row.try_get("threshold_percent")?),
            })
        })
        .collect()
}

pub async fn save_approval_rules(
    pool: &PgPool,
    actor: Actor,
    rules: &[ApprovalRule],
    now: OffsetDateTime,
) -> Result<Vec<ApprovalRule>, PlannerError> {
    if rules
        .iter()
        .any(|rule| rule.role_key.trim().is_empty() || !(1..=100).contains(&rule.threshold_percent))
    {
        return Err(PlannerError::Invalid(
            "Each rule needs a role and a threshold from 1 to 100 percent.".to_owned(),
        ));
    }
    let mut transaction = pool.begin().await?;
    for rule in rules {
        sqlx::query(
            "INSERT INTO planner_approval_rules (role_key, mode, threshold_percent, updated_at)
             VALUES ($1, $2::planner_approval_mode, $3, $4)
             ON CONFLICT (role_key) DO UPDATE SET mode = EXCLUDED.mode, threshold_percent = EXCLUDED.threshold_percent, updated_at = EXCLUDED.updated_at",
        )
        .bind(&rule.role_key)
        .bind(text_of(&rule.mode))
        .bind(signed(rule.threshold_percent))
        .bind(now)
        .execute(&mut *transaction)
        .await?;
    }
    audit(
        &mut transaction,
        actor.id,
        "/api/planner/approval-rules",
        "saved",
        now,
    )
    .await?;
    transaction.commit().await?;
    approval_rules(pool).await
}

const ROLE_ORDER: [&str; 2] = ["admin", "faculty"];

async fn rule_for(
    pool: &PgPool,
    user: Uuid,
    now: OffsetDateTime,
) -> Result<(ApprovalMode, u32), PlannerError> {
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT roles.key FROM role_assignments
         JOIN roles ON roles.id = role_assignments.role_id
         WHERE role_assignments.user_id = $1
           AND (role_assignments.expires_at IS NULL OR role_assignments.expires_at > $2)",
    )
    .bind(user)
    .bind(now)
    .fetch_all(pool)
    .await?;
    let rules = approval_rules(pool).await?;
    let mut ordered: Vec<&String> = ROLE_ORDER
        .iter()
        .filter_map(|key| keys.iter().find(|held| held == key))
        .collect();
    ordered.extend(
        keys.iter()
            .filter(|key| !ROLE_ORDER.contains(&key.as_str()) && key.as_str() != "student"),
    );
    ordered.extend(keys.iter().filter(|key| key.as_str() == "student"));
    Ok(ordered
        .iter()
        .find_map(|key| rules.iter().find(|rule| &rule.role_key == *key))
        .map_or((ApprovalMode::Manual, 85), |rule| {
            (rule.mode, rule.threshold_percent)
        }))
}

async fn load_calendar(
    pool: &PgPool,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Calendar, PlannerError> {
    let turns = sqlx::query(
        "SELECT share_id, slot, user_id, starts_at, ends_at FROM planner_turns
         WHERE state IN ('planned', 'notified', 'active')
           AND tstzrange(starts_at, ends_at) && tstzrange($1, $2)",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    let blocks = sqlx::query(
        "SELECT starts_at, ends_at FROM planner_reservations
         WHERE kind = 'block' AND state = 'confirmed'
           AND tstzrange(starts_at, ends_at) && tstzrange($1, $2)",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    let mut calendar = Calendar::default();
    for row in &turns {
        let slot: i16 = row.try_get("slot")?;
        calendar.turns.push(BusyTurn {
            share_id: row.try_get("share_id")?,
            slot: u8::try_from(slot).unwrap_or(0),
            user_id: row.try_get("user_id")?,
            starts_at: row.try_get("starts_at")?,
            ends_at: row.try_get("ends_at")?,
        });
    }
    for row in &blocks {
        calendar
            .blocks
            .push((row.try_get("starts_at")?, row.try_get("ends_at")?));
    }
    Ok(calendar)
}

async fn shares(pool: &PgPool, settings: &PlannerSettings) -> Result<Vec<String>, PlannerError> {
    Ok(sqlx::query_scalar(
        "SELECT planner_shares.id FROM planner_shares
         JOIN planner_gpus ON planner_gpus.id = planner_shares.gpu_id
         WHERE planner_gpus.in_service
           AND (planner_gpus.role = 'student_lab' OR (planner_gpus.role = 'research' AND $1))
         ORDER BY planner_gpus.role, planner_shares.id",
    )
    .bind(settings.labs_borrow_research_gpu)
    .fetch_all(pool)
    .await?)
}

struct LabShape {
    title: String,
    gpu_minutes: u32,
    gpu_experiment: Option<Uuid>,
    slots: u32,
    too_much_memory: bool,
    warnings: Vec<String>,
    students: Vec<Uuid>,
}

async fn lab_shape(
    pool: &PgPool,
    request: &LabRequest,
    settings: &PlannerSettings,
) -> Result<LabShape, PlannerError> {
    let lab = sqlx::query(
        "SELECT labs_labs.title, labs_versions.published_at FROM labs_versions
         JOIN labs_labs ON labs_labs.id = labs_versions.lab_id
         WHERE labs_versions.lab_id = $1 AND labs_versions.number = $2",
    )
    .bind(request.lab_id)
    .bind(request.lab_version)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| PlannerError::NotFound("There is no such lab version.".to_owned()))?;
    let published: Option<OffsetDateTime> = lab.try_get("published_at")?;
    if published.is_none() {
        return Err(PlannerError::Invalid(
            "Publish this lab before booking it.".to_owned(),
        ));
    }
    let title: String = lab.try_get("title")?;
    let experiments = sqlx::query(
        "SELECT id, minutes, measured_memory_mb FROM labs_experiments
         WHERE lab_id = $1 AND lab_version = $2 AND device = 'gpu' ORDER BY position",
    )
    .bind(request.lab_id)
    .bind(request.lab_version)
    .fetch_all(pool)
    .await?;
    let mut warnings = Vec::new();
    let mut gpu_minutes = 0_u32;
    let mut memory = Some(0_u32);
    for row in &experiments {
        gpu_minutes += unsigned(row.try_get("minutes")?);
        let measured: Option<i32> = row.try_get("measured_memory_mb")?;
        memory = match (memory, measured) {
            (Some(most), Some(this)) => Some(most.max(unsigned(this))),
            _ => None,
        };
    }
    let gpu_experiment = if experiments.len() == 1 {
        Some(experiments[0].try_get("id")?)
    } else {
        None
    };
    let mut too_much_memory = false;
    let slots = match memory {
        None => {
            warnings.push(
                "GPU memory has not been measured by a trial run; the plan assumes one quarter share per student.".to_owned(),
            );
            1
        }
        Some(memory) => capacity::slots_per_student(memory, settings).unwrap_or_else(|| {
            too_much_memory = true;
            warnings.push(format!(
                "The lab needs {memory} MB of GPU memory, more than one share holds. Reduce memory use before booking."
            ));
            SLOTS_PER_SHARE
        }),
    };
    let students: Vec<Uuid> = sqlx::query_scalar(
        "SELECT users.id FROM people_enrolments
         JOIN users ON lower(users.email) = lower(people_enrolments.email)
         WHERE people_enrolments.cohort_id = $1 AND users.disabled_at IS NULL
         ORDER BY people_enrolments.roll_number, users.id",
    )
    .bind(request.cohort_id)
    .fetch_all(pool)
    .await?;
    let enrolled: i64 =
        sqlx::query_scalar("SELECT count(*) FROM people_enrolments WHERE cohort_id = $1")
            .bind(request.cohort_id)
            .fetch_one(pool)
            .await?;
    let missing = enrolled - i64::try_from(students.len()).unwrap_or(0);
    if missing > 0 {
        warnings.push(format!(
            "{missing} students on the class list have not signed in yet and get no GPU turn until they do."
        ));
    }
    Ok(LabShape {
        title,
        gpu_minutes,
        gpu_experiment,
        slots,
        too_much_memory,
        warnings,
        students,
    })
}

struct Week {
    reservation: Reservation,
    outcome: Outcome,
}

struct Planned {
    preview: PlanPreview,
    weeks: Vec<Week>,
    gpu_experiment: Option<Uuid>,
}

fn validate_lab(request: &LabRequest) -> Result<(), PlannerError> {
    if request.minutes == 0 || request.minutes > MAX_MINUTES {
        return Err(PlannerError::Invalid(format!(
            "A lab lasts 1 to {MAX_MINUTES} minutes."
        )));
    }
    if request.repeat_weeks > MAX_REPEAT_WEEKS {
        return Err(PlannerError::Invalid(format!(
            "A timetable repeats for at most {MAX_REPEAT_WEEKS} weeks."
        )));
    }
    Ok(())
}

fn conflict_warnings(weeks: &[Week]) -> Vec<String> {
    let mut warnings = Vec::new();
    if weeks.iter().any(|week| week.outcome.blocked) {
        warnings.push("Part of this time is blocked by an administrator.".to_owned());
    }
    if weeks.iter().any(|week| week.outcome.busy_students) {
        warnings.push("Some students already hold a GPU turn at this time.".to_owned());
    }
    warnings
}

fn alternatives(
    failed: &LabInput<'_>,
    calendar: &Calendar,
    settings: &PlannerSettings,
    threshold: u32,
    slots: u32,
) -> Vec<Alternative> {
    let mut options: Vec<Alternative> = plan::other_times(failed, calendar, settings, threshold, 3)
        .into_iter()
        .map(|starts_at| Alternative::OtherTime { starts_at })
        .collect();
    if let Some(minutes) = plan::longer_lab(failed, calendar, settings, threshold) {
        options.push(Alternative::LongerLab { minutes });
    }
    if slots < SLOTS_PER_SHARE {
        options.push(Alternative::SmallerGroups {
            students_per_share: (SLOTS_PER_SHARE / slots / 2).max(1),
        });
    }
    options.push(Alternative::AskAdmin);
    options
}

async fn plan_request(
    pool: &PgPool,
    actor: Actor,
    request: &LabRequest,
    now: OffsetDateTime,
) -> Result<Planned, PlannerError> {
    validate_lab(request)?;
    let settings = settings(pool).await?;
    let shape = lab_shape(pool, request, &settings).await?;
    let shares = shares(pool, &settings).await?;
    let (mode, threshold) = rule_for(pool, actor.id, now).await?;
    let weeks_count = request.repeat_weeks.max(1);
    let horizon_end =
        request.starts_at + Duration::weeks(i64::from(weeks_count)) + Duration::days(15);
    let mut calendar =
        load_calendar(pool, request.starts_at - Duration::days(1), horizon_end).await?;
    let series_id = (weeks_count > 1).then(Uuid::new_v4);
    let mut weeks = Vec::new();
    let mut first_failure = None;
    for week in 0..weeks_count {
        let starts_at = request.starts_at + Duration::weeks(i64::from(week));
        let input = LabInput {
            students: &shape.students,
            starts_at,
            minutes: request.minutes,
            gpu_minutes: shape.gpu_minutes,
            slots_per_student: shape.slots,
            shares: &shares,
            ignore_blocks: false,
        };
        let outcome = plan::plan_lab(&input, &calendar, &settings, threshold);
        if !outcome.fits() && first_failure.is_none() {
            first_failure = Some(input.clone());
        }
        if let Some(planned) = &outcome.plan {
            calendar.add(&planned.turns);
        }
        weeks.push(Week {
            reservation: Reservation {
                id: Uuid::new_v4(),
                kind: Kind::Lab,
                state: State::Requested,
                title: shape.title.clone(),
                cohort_id: Some(request.cohort_id),
                assignment_id: request.assignment_id,
                user_id: None,
                starts_at,
                ends_at: plan::ends(starts_at, request.minutes),
                students: u32::try_from(shape.students.len()).unwrap_or(u32::MAX),
                gpu_minutes_needed: outcome.needed,
                gpu_minutes_offered: outcome.offered,
                slots_per_student: u8::try_from(shape.slots).unwrap_or(1),
                series_id,
                reason: String::new(),
            },
            outcome,
        });
    }
    let mut warnings = shape.warnings.clone();
    if shares.is_empty() {
        warnings.push("No GPU shares are set up for student labs.".to_owned());
    }
    let decision = if shape.too_much_memory {
        Decision::NeedsAdmin {
            reason: "The lab needs more GPU memory than one share holds.".to_owned(),
        }
    } else if let Some(failed) = first_failure {
        let calendar =
            load_calendar(pool, request.starts_at - Duration::days(1), horizon_end).await?;
        let options = alternatives(&failed, &calendar, &settings, threshold, shape.slots);
        warnings.extend(conflict_warnings(&weeks));
        Decision::Alternatives { options }
    } else if mode == ApprovalMode::Automatic {
        Decision::Approved
    } else {
        Decision::NeedsAdmin {
            reason: "Bookings by your role are approved by an administrator.".to_owned(),
        }
    };
    if decision == Decision::Approved {
        for week in &mut weeks {
            week.reservation.state = State::Confirmed;
        }
    }
    let first = weeks.first().map(|week| &week.outcome);
    let plan = first.and_then(|outcome| outcome.plan.as_ref());
    let preview = PlanPreview {
        reservations: weeks.iter().map(|week| week.reservation.clone()).collect(),
        groups: plan.map_or(0, |plan| u32::try_from(plan.groups.len()).unwrap_or(0)),
        turn_minutes: plan.map_or(0, |plan| plan.turn_minutes),
        gpu_minutes_per_student: plan.map_or(0, |plan| plan.working_minutes),
        seats: first.map_or(0, |outcome| outcome.seats),
        decision,
        warnings,
    };
    Ok(Planned {
        preview,
        weeks,
        gpu_experiment: shape.gpu_experiment,
    })
}

pub async fn preview(
    pool: &PgPool,
    actor: Actor,
    request: &LabRequest,
    now: OffsetDateTime,
) -> Result<PlanPreview, PlannerError> {
    Ok(plan_request(pool, actor, request, now).await?.preview)
}

pub async fn book_lab(
    pool: &PgPool,
    actor: Actor,
    request: &LabRequest,
    now: OffsetDateTime,
) -> Result<PlanPreview, PlannerError> {
    let planned = plan_request(pool, actor, request, now).await?;
    let confirmed = planned.preview.decision == Decision::Approved;
    let mut transaction = pool.begin().await?;
    for week in &planned.weeks {
        insert_reservation(
            &mut transaction,
            &week.reservation,
            actor.id,
            Some((request.lab_id, request.lab_version)),
            confirmed.then_some(now),
        )
        .await?;
        if confirmed && let Some(plan) = &week.outcome.plan {
            insert_turns(
                &mut transaction,
                week.reservation.id,
                &plan.turns,
                planned.gpu_experiment,
            )
            .await?;
        }
        audit(
            &mut transaction,
            actor.id,
            &format!("/api/planner/reservations/{}", week.reservation.id),
            if confirmed { "booked" } else { "requested" },
            now,
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(planned.preview)
}

async fn insert_reservation(
    connection: &mut PgConnection,
    reservation: &Reservation,
    requested_by: Uuid,
    lab: Option<(Uuid, i32)>,
    decided_at: Option<OffsetDateTime>,
) -> Result<(), PlannerError> {
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, cohort_id, assignment_id, user_id, title, starts_at, ends_at, students, gpu_minutes_needed, gpu_minutes_offered, slots_per_student, series_id, requested_by, decided_by, decided_at, reason, lab_id, lab_version)
         VALUES ($1, $2::planner_kind, $3::planner_state, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20)",
    )
    .bind(reservation.id)
    .bind(text_of(&reservation.kind))
    .bind(text_of(&reservation.state))
    .bind(reservation.cohort_id)
    .bind(reservation.assignment_id)
    .bind(reservation.user_id)
    .bind(&reservation.title)
    .bind(reservation.starts_at)
    .bind(reservation.ends_at)
    .bind(signed(reservation.students))
    .bind(signed(reservation.gpu_minutes_needed))
    .bind(signed(reservation.gpu_minutes_offered))
    .bind(i16::from(reservation.slots_per_student))
    .bind(reservation.series_id)
    .bind(requested_by)
    .bind(decided_at.map(|_| requested_by))
    .bind(decided_at)
    .bind(&reservation.reason)
    .bind(lab.map(|lab| lab.0))
    .bind(lab.map(|lab| lab.1))
    .execute(&mut *connection)
    .await?;
    Ok(())
}

async fn insert_turns(
    connection: &mut PgConnection,
    reservation: Uuid,
    turns: &[PlannedTurn],
    experiment: Option<Uuid>,
) -> Result<(), PlannerError> {
    let mut groups: Vec<(u32, Uuid)> = Vec::new();
    for turn in turns {
        if !groups.iter().any(|(number, _)| *number == turn.group) {
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO planner_groups (id, reservation_id, number) VALUES ($1, $2, $3)",
            )
            .bind(id)
            .bind(reservation)
            .bind(signed(turn.group))
            .execute(&mut *connection)
            .await?;
            groups.push((turn.group, id));
        }
    }
    let mut members: Vec<Uuid> = Vec::new();
    for turn in turns {
        let group = groups
            .iter()
            .find(|(number, _)| *number == turn.group)
            .map(|(_, id)| *id);
        if !members.contains(&turn.user_id) {
            members.push(turn.user_id);
            sqlx::query(
                "INSERT INTO planner_group_members (group_id, reservation_id, user_id) VALUES ($1, $2, $3)",
            )
            .bind(group)
            .bind(reservation)
            .bind(turn.user_id)
            .execute(&mut *connection)
            .await?;
        }
        sqlx::query(
            "INSERT INTO planner_turns (id, reservation_id, group_id, experiment_id, user_id, share_id, slot, starts_at, ends_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(Uuid::new_v4())
        .bind(reservation)
        .bind(group)
        .bind(experiment)
        .bind(turn.user_id)
        .bind(&turn.share_id)
        .bind(i16::from(turn.slot))
        .bind(turn.starts_at)
        .bind(turn.ends_at)
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

fn week_start(at: OffsetDateTime) -> OffsetDateTime {
    let day = at.to_offset(time::UtcOffset::UTC);
    let back = i64::from(day.weekday().number_days_from_monday());
    day.replace_time(time::Time::MIDNIGHT) - Duration::days(back)
}

fn personal_turn(
    calendar: &Calendar,
    shares: &[String],
    user: Uuid,
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
    ignore_blocks: bool,
) -> Option<PlannedTurn> {
    if (!ignore_blocks && calendar.blocked(starts_at, ends_at))
        || calendar.student_busy(user, starts_at, ends_at)
    {
        return None;
    }
    calendar
        .free_seats(shares, 1, starts_at, ends_at)
        .into_iter()
        .next()
        .map(|seat| PlannedTurn {
            group: 0,
            user_id: user,
            share_id: seat.share_id,
            slot: seat.first_slot,
            starts_at,
            ends_at,
        })
}

pub async fn request(
    pool: &PgPool,
    actor: Actor,
    request: &PersonalRequest,
    now: OffsetDateTime,
) -> Result<Reservation, PlannerError> {
    if !matches!(
        request.kind,
        Kind::Practice | Kind::Personal | Kind::CatchUp
    ) {
        return Err(PlannerError::Invalid(
            "Ask for practice, personal use or a catch-up session here.".to_owned(),
        ));
    }
    if request.minutes == 0 || request.minutes > MAX_MINUTES {
        return Err(PlannerError::Invalid(format!(
            "A request lasts 1 to {MAX_MINUTES} minutes."
        )));
    }
    let settings = settings(pool).await?;
    let ends_at = plan::ends(request.starts_at, request.minutes);
    if request.kind == Kind::Practice {
        let week = week_start(request.starts_at);
        let used: i64 = sqlx::query_scalar(
            "SELECT COALESCE(sum(EXTRACT(EPOCH FROM (ends_at - starts_at)) / 60), 0)::bigint FROM planner_reservations
             WHERE user_id = $1 AND kind = 'practice' AND state IN ('requested', 'confirmed', 'finished')
               AND starts_at >= $2 AND starts_at < $3",
        )
        .bind(actor.id)
        .bind(week)
        .bind(week + Duration::weeks(1))
        .fetch_one(pool)
        .await?;
        let used = u32::try_from(used).unwrap_or(u32::MAX);
        if used.saturating_add(request.minutes) > settings.practice_minutes_per_week {
            return Err(PlannerError::PracticeLimit(format!(
                "Practice is limited to {} minutes a week; you have {} minutes left this week.",
                settings.practice_minutes_per_week,
                settings.practice_minutes_per_week.saturating_sub(used)
            )));
        }
    }
    let (mode, _) = rule_for(pool, actor.id, now).await?;
    let shares = shares(pool, &settings).await?;
    let calendar = load_calendar(pool, request.starts_at, ends_at).await?;
    let turn = personal_turn(
        &calendar,
        &shares,
        actor.id,
        request.starts_at,
        ends_at,
        false,
    );
    let confirmed = turn.is_some() && mode == ApprovalMode::Automatic;
    let reservation = Reservation {
        id: Uuid::new_v4(),
        kind: request.kind,
        state: if confirmed {
            State::Confirmed
        } else {
            State::Requested
        },
        title: match request.kind {
            Kind::Practice => "Practice",
            Kind::CatchUp => "Catch-up",
            _ => "Personal use",
        }
        .to_owned(),
        cohort_id: None,
        assignment_id: None,
        user_id: Some(actor.id),
        starts_at: request.starts_at,
        ends_at,
        students: 1,
        gpu_minutes_needed: request.minutes,
        gpu_minutes_offered: if turn.is_some() { request.minutes } else { 0 },
        slots_per_student: 1,
        series_id: None,
        reason: request.reason.trim().to_owned(),
    };
    let mut transaction = pool.begin().await?;
    insert_reservation(
        &mut transaction,
        &reservation,
        actor.id,
        None,
        confirmed.then_some(now),
    )
    .await?;
    if confirmed && let Some(turn) = turn {
        insert_single_turn(&mut transaction, reservation.id, &turn).await?;
    }
    audit(
        &mut transaction,
        actor.id,
        &format!("/api/planner/reservations/{}", reservation.id),
        if confirmed { "booked" } else { "requested" },
        now,
    )
    .await?;
    transaction.commit().await?;
    Ok(reservation)
}

async fn insert_single_turn(
    connection: &mut PgConnection,
    reservation: Uuid,
    turn: &PlannedTurn,
) -> Result<(), PlannerError> {
    sqlx::query(
        "INSERT INTO planner_turns (id, reservation_id, user_id, share_id, slot, starts_at, ends_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(Uuid::new_v4())
    .bind(reservation)
    .bind(turn.user_id)
    .bind(&turn.share_id)
    .bind(i16::from(turn.slot))
    .bind(turn.starts_at)
    .bind(turn.ends_at)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

pub async fn block(
    pool: &PgPool,
    actor: Actor,
    request: &BlockRequest,
    now: OffsetDateTime,
) -> Result<Reservation, PlannerError> {
    let reason = request.reason.trim();
    if reason.is_empty() {
        return Err(PlannerError::Invalid(
            "Say why this time is blocked.".to_owned(),
        ));
    }
    if request.ends_at <= request.starts_at {
        return Err(PlannerError::Invalid(
            "A block ends after it starts.".to_owned(),
        ));
    }
    let reservation = Reservation {
        id: Uuid::new_v4(),
        kind: Kind::Block,
        state: State::Confirmed,
        title: reason.to_owned(),
        cohort_id: None,
        assignment_id: None,
        user_id: None,
        starts_at: request.starts_at,
        ends_at: request.ends_at,
        students: 0,
        gpu_minutes_needed: 0,
        gpu_minutes_offered: 0,
        slots_per_student: 1,
        series_id: None,
        reason: reason.to_owned(),
    };
    let mut transaction = pool.begin().await?;
    insert_reservation(&mut transaction, &reservation, actor.id, None, Some(now)).await?;
    audit(
        &mut transaction,
        actor.id,
        &format!("/api/planner/reservations/{}", reservation.id),
        &format!("blocked: {reason}"),
        now,
    )
    .await?;
    transaction.commit().await?;
    Ok(reservation)
}

pub async fn calendar(
    pool: &PgPool,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<Reservation>, PlannerError> {
    if to <= from || to - from > Duration::days(400) {
        return Err(PlannerError::Invalid(
            "Choose a range that ends after it starts and spans at most 400 days.".to_owned(),
        ));
    }
    let rows = sqlx::query(&format!(
        "SELECT {RESERVATION_COLUMNS} FROM planner_reservations
         WHERE tstzrange(starts_at, ends_at) && tstzrange($1, $2)
         ORDER BY starts_at, priority, created_at"
    ))
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| reservation_of(row).map(|stored| stored.reservation))
        .collect()
}

async fn stored(pool: &PgPool, id: Uuid) -> Result<Stored, PlannerError> {
    let row = sqlx::query(&format!(
        "SELECT {RESERVATION_COLUMNS} FROM planner_reservations WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| PlannerError::NotFound("There is no such reservation.".to_owned()))?;
    reservation_of(&row)
}

pub async fn turns(pool: &PgPool, id: Uuid) -> Result<Vec<Turn>, PlannerError> {
    stored(pool, id).await?;
    let rows = sqlx::query(
        "SELECT planner_turns.id, planner_turns.reservation_id, planner_groups.number, planner_turns.experiment_id,
                planner_turns.user_id, planner_turns.share_id, planner_turns.slot, planner_turns.starts_at,
                planner_turns.ends_at, planner_turns.state::text AS state
         FROM planner_turns LEFT JOIN planner_groups ON planner_groups.id = planner_turns.group_id
         WHERE planner_turns.reservation_id = $1
         ORDER BY planner_turns.starts_at, planner_turns.share_id, planner_turns.slot",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            let state: String = row.try_get("state")?;
            let group: Option<i32> = row.try_get("number")?;
            let slot: i16 = row.try_get("slot")?;
            Ok(Turn {
                id: row.try_get("id")?,
                reservation_id: row.try_get("reservation_id")?,
                group: group.map(unsigned),
                experiment_id: row.try_get("experiment_id")?,
                user_id: row.try_get("user_id")?,
                share_id: row.try_get("share_id")?,
                slot: u8::try_from(slot).unwrap_or(0),
                starts_at: row.try_get("starts_at")?,
                ends_at: row.try_get("ends_at")?,
                state: enum_text::<TurnState>(&state)?,
            })
        })
        .collect()
}

async fn approve(
    pool: &PgPool,
    transaction: &mut PgConnection,
    id: Uuid,
    current: &Stored,
    decision: &DecideRequest,
    reason: &str,
) -> Result<(), PlannerError> {
    let settings = settings(pool).await?;
    let shares = shares(pool, &settings).await?;
    let reservation = &current.reservation;
    let calendar = load_calendar(pool, reservation.starts_at, reservation.ends_at).await?;
    if decision.override_blocks {
        sqlx::query("UPDATE planner_reservations SET override = true, reason = $2 WHERE id = $1")
            .bind(id)
            .bind(reason)
            .execute(&mut *transaction)
            .await?;
    }
    if reservation.kind == Kind::Lab {
        let (lab_id, lab_version) = current.lab.ok_or_else(|| {
            PlannerError::Conflict("This lab booking has no lab recorded.".to_owned())
        })?;
        let request = LabRequest {
            cohort_id: reservation.cohort_id.unwrap_or_default(),
            assignment_id: reservation.assignment_id,
            lab_id,
            lab_version,
            starts_at: reservation.starts_at,
            minutes: u32::try_from((reservation.ends_at - reservation.starts_at).whole_minutes())
                .unwrap_or(0),
            repeat_weeks: 1,
        };
        let shape = lab_shape(pool, &request, &settings).await?;
        let input = LabInput {
            students: &shape.students,
            starts_at: request.starts_at,
            minutes: request.minutes,
            gpu_minutes: shape.gpu_minutes,
            slots_per_student: shape.slots,
            shares: &shares,
            ignore_blocks: decision.override_blocks,
        };
        let outcome = plan::plan_lab(&input, &calendar, &settings, 100);
        let plan = outcome
            .plan
            .as_ref()
            .filter(|_| (!outcome.blocked || decision.override_blocks) && !outcome.busy_students)
            .ok_or_else(|| {
                PlannerError::Conflict(
                    "There are not enough free seats at this time any more. Decline it or block another time.".to_owned(),
                )
            })?;
        insert_turns(&mut *transaction, id, &plan.turns, shape.gpu_experiment).await?;
        sqlx::query("UPDATE planner_reservations SET gpu_minutes_offered = $2, gpu_minutes_needed = $3 WHERE id = $1")
            .bind(id)
            .bind(signed(outcome.offered))
            .bind(signed(outcome.needed))
            .execute(&mut *transaction)
            .await?;
    } else if reservation.kind != Kind::Block {
        let user = reservation.user_id.unwrap_or(current.requested_by);
        let turn = personal_turn(
            &calendar,
            &shares,
            user,
            reservation.starts_at,
            reservation.ends_at,
            decision.override_blocks,
        )
        .ok_or_else(|| {
            PlannerError::Conflict("No GPU seat is free at this time any more.".to_owned())
        })?;
        insert_single_turn(&mut *transaction, id, &turn).await?;
    }
    Ok(())
}

pub async fn decide(
    pool: &PgPool,
    actor: Actor,
    id: Uuid,
    decision: &DecideRequest,
    now: OffsetDateTime,
) -> Result<Reservation, PlannerError> {
    let current = stored(pool, id).await?;
    if current.reservation.state != State::Requested {
        return Err(PlannerError::Conflict(
            "Only a request waiting for a decision can be approved or declined.".to_owned(),
        ));
    }
    let reason = decision.reason.trim();
    if (!decision.approve || decision.override_blocks) && reason.is_empty() {
        return Err(PlannerError::Invalid(
            "Give a reason when declining or overriding a block.".to_owned(),
        ));
    }
    let mut transaction = pool.begin().await?;
    if decision.approve {
        approve(pool, &mut transaction, id, &current, decision, reason).await?;
    }
    sqlx::query(
        "UPDATE planner_reservations SET state = $2::planner_state, decided_by = $3, decided_at = $4,
                reason = CASE WHEN $5 = '' THEN reason ELSE $5 END, updated_at = $4
         WHERE id = $1",
    )
    .bind(id)
    .bind(if decision.approve { "confirmed" } else { "declined" })
    .bind(actor.id)
    .bind(now)
    .bind(reason)
    .execute(&mut *transaction)
    .await?;
    audit(
        &mut transaction,
        actor.id,
        &format!("/api/planner/reservations/{id}/decide"),
        &format!(
            "{}{}: {reason}",
            if decision.approve {
                "approved"
            } else {
                "declined"
            },
            if decision.override_blocks {
                " with override"
            } else {
                ""
            }
        ),
        now,
    )
    .await?;
    transaction.commit().await?;
    Ok(stored(pool, id).await?.reservation)
}

pub async fn cancel(
    pool: &PgPool,
    actor: Actor,
    id: Uuid,
    reason: &str,
    now: OffsetDateTime,
) -> Result<Cancelled, PlannerError> {
    let current = stored(pool, id).await?;
    if !actor.manager && current.requested_by != actor.id {
        return Err(PlannerError::Forbidden(
            "Only the person who booked this or an administrator can cancel it.".to_owned(),
        ));
    }
    if !matches!(
        current.reservation.state,
        State::Requested | State::Confirmed
    ) {
        return Err(PlannerError::Conflict(
            "This reservation is already closed.".to_owned(),
        ));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(PlannerError::Invalid(
            "Say why this is cancelled; students are told.".to_owned(),
        ));
    }
    let emails: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT users.email FROM users
         WHERE users.email IS NOT NULL AND users.id IN (
             SELECT user_id FROM planner_turns WHERE reservation_id = $1 AND user_id IS NOT NULL
             UNION SELECT user_id FROM planner_group_members WHERE reservation_id = $1
             UNION SELECT user_id FROM planner_reservations WHERE id = $1 AND user_id IS NOT NULL
         )
         ORDER BY users.email",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    let mut transaction = pool.begin().await?;
    sqlx::query(
        "UPDATE planner_turns SET state = 'cancelled', updated_at = $2
         WHERE reservation_id = $1 AND state IN ('planned', 'notified', 'active')",
    )
    .bind(id)
    .bind(now)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "UPDATE planner_reservations SET state = 'cancelled', decided_by = $2, decided_at = $3, reason = $4, updated_at = $3
         WHERE id = $1",
    )
    .bind(id)
    .bind(actor.id)
    .bind(now)
    .bind(reason)
    .execute(&mut *transaction)
    .await?;
    audit(
        &mut transaction,
        actor.id,
        &format!("/api/planner/reservations/{id}/cancel"),
        &format!("cancelled: {reason}"),
        now,
    )
    .await?;
    transaction.commit().await?;
    Ok(Cancelled {
        reservation: stored(pool, id).await?.reservation,
        emails,
    })
}

async fn audit(
    connection: &mut PgConnection,
    actor: Uuid,
    path: &str,
    what: &str,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    let id = AuditId::generate();
    let request_id = format!("planner {what}");
    studio_db::store::begin_audit(
        &mut *connection,
        &NewAuditEvent {
            id,
            request_id: &request_id,
            actor: Some(actor),
            method: "PLANNER",
            path,
            plugin: Some("planner"),
            at: now,
        },
    )
    .await?;
    studio_db::store::finish_audit(&mut *connection, id, 200, now).await?;
    Ok(())
}
