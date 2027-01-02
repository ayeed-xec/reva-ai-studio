use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};
use studio_db::audit::{AuditId, NewAuditEvent};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::capacity::{self, SLOTS_PER_SHARE, Shape};
use crate::contract::{
    Alternative, ApprovalMode, ApprovalRule, BlockRequest, DecideRequest, Decision, Kind,
    LabRequest, PersonalRequest, PlanOverrides, PlanPreview, PlanRow, Reservation, State, Turn,
    TurnState,
};
use crate::directory::Directory;
use crate::error::PlannerError;
use crate::plan::{self, BusyTurn, Calendar, LabInput, Outcome, PlannedTurn};
use crate::settings::{PlannerSettings, SETTINGS_NAME};

#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub pool: &'a PgPool,
    pub directory: &'a dyn Directory,
}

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
    pub people: Vec<Uuid>,
}

const START_GRACE: Duration = Duration::minutes(5);
const RESERVATION_COLUMNS: &str = "id, kind::text AS kind, state::text AS state, title, cohort_id, assignment_id, user_id, starts_at, ends_at, students, gpu_minutes_needed, gpu_minutes_offered, slots_per_student, series_id, reason, requested_by, lab_id, lab_version, override";

pub(crate) fn enum_text<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, PlannerError> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| PlannerError::Invalid(format!("unknown value {text}")))
}

fn text_of<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

pub(crate) fn unsigned(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

pub(crate) fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

pub(crate) struct Stored {
    pub(crate) reservation: Reservation,
    pub(crate) requested_by: Uuid,
    pub(crate) lab: Option<(Uuid, i32)>,
    pub(crate) overridden: bool,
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
        overridden: row.try_get("override")?,
    })
}

pub async fn settings(ctx: Ctx<'_>) -> Result<PlannerSettings, PlannerError> {
    let value = ctx.directory.setting(ctx.pool, SETTINGS_NAME).await?;
    Ok(value
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

pub async fn save_settings(
    ctx: Ctx<'_>,
    actor: Actor,
    settings: &PlannerSettings,
    now: OffsetDateTime,
) -> Result<PlannerSettings, PlannerError> {
    let pool = ctx.pool;
    if !settings.is_valid() {
        return Err(PlannerError::Invalid(
            "These planner settings are out of range: the threshold must be 1 to 100, margins at most 200, changeover at most 60 minutes, and shares above zero.".to_owned(),
        ));
    }
    let value =
        serde_json::to_value(settings).map_err(|error| PlannerError::Invalid(error.to_string()))?;
    let mut transaction = locked_transaction(pool).await?;
    ctx.directory
        .save_setting(pool, SETTINGS_NAME, value, actor.id, now)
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

pub async fn approval_rules(ctx: Ctx<'_>) -> Result<Vec<ApprovalRule>, PlannerError> {
    let pool = ctx.pool;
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
    ctx: Ctx<'_>,
    actor: Actor,
    rules: &[ApprovalRule],
    now: OffsetDateTime,
) -> Result<Vec<ApprovalRule>, PlannerError> {
    let pool = ctx.pool;
    if rules
        .iter()
        .any(|rule| rule.role_key.trim().is_empty() || !(1..=100).contains(&rule.threshold_percent))
    {
        return Err(PlannerError::Invalid(
            "Each rule needs a role and a threshold between 1 and 100 percent.".to_owned(),
        ));
    }
    let mut transaction = locked_transaction(pool).await?;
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
    approval_rules(ctx).await
}

const NO_LAB_GPUS: &str = "This lab needs a GPU, and no GPU is set up for student labs. Add one on the GPU planning page, then approve this booking.";
const ROLE_ORDER: [&str; 2] = ["admin", "faculty"];

pub(crate) async fn rule_for(
    ctx: Ctx<'_>,
    user: Uuid,
    now: OffsetDateTime,
) -> Result<(ApprovalMode, u32), PlannerError> {
    let keys = ctx.directory.role_keys(ctx.pool, user, now).await?;
    let rules = approval_rules(ctx).await?;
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
    connection: &mut PgConnection,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Calendar, PlannerError> {
    load_calendar_without(connection, from, to, None).await
}

pub(crate) async fn load_calendar_without(
    connection: &mut PgConnection,
    from: OffsetDateTime,
    to: OffsetDateTime,
    without: Option<Uuid>,
) -> Result<Calendar, PlannerError> {
    let turns = sqlx::query(
        "SELECT share_id, slot, user_id, starts_at, ends_at FROM planner_turns
         WHERE state IN ('planned', 'notified', 'active')
           AND tstzrange(starts_at, ends_at) && tstzrange($1, $2)
           AND ($3::uuid IS NULL OR reservation_id <> $3)",
    )
    .bind(from)
    .bind(to)
    .bind(without)
    .fetch_all(&mut *connection)
    .await?;
    let blocks = sqlx::query(
        "SELECT starts_at, ends_at FROM planner_reservations
         WHERE kind = 'block' AND state = 'confirmed'
           AND tstzrange(starts_at, ends_at) && tstzrange($1, $2)",
    )
    .bind(from)
    .bind(to)
    .fetch_all(&mut *connection)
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

pub async fn plannable_shares(ctx: Ctx<'_>) -> Result<Vec<String>, PlannerError> {
    let settings = settings(ctx).await?;
    shares(ctx, &settings).await
}

pub(crate) async fn shares(
    ctx: Ctx<'_>,
    settings: &PlannerSettings,
) -> Result<Vec<String>, PlannerError> {
    let pool = ctx.pool;
    Ok(sqlx::query_scalar(
        "SELECT planner_shares.id FROM planner_shares
         JOIN planner_gpus ON planner_gpus.id = planner_shares.gpu_id
         WHERE planner_gpus.in_service
           AND planner_shares.in_service
           AND (planner_gpus.role = 'student_lab' OR (planner_gpus.role = 'research' AND $1))
         ORDER BY planner_gpus.role, planner_shares.id",
    )
    .bind(settings.labs_borrow_research_gpu)
    .fetch_all(pool)
    .await?)
}

pub(crate) struct LabShape {
    pub(crate) title: String,
    pub(crate) gpu_minutes: u32,
    pub(crate) gpu_experiment: Option<Uuid>,
    pub(crate) slots: u32,
    pub(crate) memory_mb: Option<u32>,
    pub(crate) too_much_memory: bool,
    pub(crate) warnings: Vec<String>,
    pub(crate) students: Vec<Uuid>,
}

pub(crate) struct Shaped {
    pub(crate) slots: u32,
    pub(crate) shape: Shape,
    pub(crate) over_memory: bool,
    pub(crate) memory_warning: Option<String>,
}

pub(crate) fn shaped(
    lab: &LabShape,
    overrides: &PlanOverrides,
    actor: Actor,
    share_gb: u32,
) -> Result<Shaped, PlannerError> {
    let slots = match overrides.students_per_share {
        Some(students) => capacity::slots_for(students).ok_or_else(|| {
            PlannerError::Invalid("Put 1, 2 or 4 students on a share.".to_owned())
        })?,
        None => lab.slots,
    };
    if overrides
        .changeover_minutes
        .is_some_and(|minutes| minutes > 60)
    {
        return Err(PlannerError::Invalid(
            "A changeover lasts at most 60 minutes.".to_owned(),
        ));
    }
    let over_memory = slots < lab.slots;
    let memory_warning = over_memory.then(|| {
        let measured = lab
            .memory_mb
            .map_or_else(|| "more".to_owned(), |mb| format!("{mb} MB of"));
        format!(
            "The trial run used {measured} GPU memory. With {} students per share each gets about {} GB, so notebooks may run out of memory.",
            capacity::students_per_share(slots),
            share_gb * slots / SLOTS_PER_SHARE
        )
    });
    if over_memory && !actor.manager {
        return Err(PlannerError::Forbidden(
            "Only an administrator can put more students on a share than the measured memory allows.".to_owned(),
        ));
    }
    if over_memory && overrides.reason.trim().is_empty() {
        return Err(PlannerError::Invalid(
            "Say why more students share a GPU than the measured memory allows.".to_owned(),
        ));
    }
    Ok(Shaped {
        slots,
        shape: Shape {
            groups: overrides.groups,
            turn_minutes: overrides.turn_minutes,
            changeover_minutes: overrides.changeover_minutes,
            seat_cap: overrides.seat_cap,
        },
        over_memory,
        memory_warning,
    })
}

pub(crate) fn plan_rows(plan: &plan::LabPlan) -> Vec<PlanRow> {
    let mut rows: Vec<PlanRow> = Vec::new();
    for (index, members) in plan.groups.iter().enumerate() {
        let group = u32::try_from(index).unwrap_or(0) + 1;
        let Some(turn) = plan.turns.iter().find(|turn| turn.group == group) else {
            continue;
        };
        rows.push(PlanRow {
            group,
            starts_at: turn.starts_at,
            ends_at: turn.ends_at,
            working_minutes: plan.working_minutes,
            students: u32::try_from(members.len()).unwrap_or(0),
        });
    }
    rows
}

pub(crate) async fn lab_shape(
    ctx: Ctx<'_>,
    request: &LabRequest,
    settings: &PlannerSettings,
) -> Result<LabShape, PlannerError> {
    let lab = ctx
        .directory
        .lab(ctx.pool, request.lab_id, request.lab_version)
        .await?
        .ok_or_else(|| PlannerError::NotFound("There is no such lab version.".to_owned()))?;
    if !lab.published {
        return Err(PlannerError::Invalid(
            "Publish this lab before booking it.".to_owned(),
        ));
    }
    let title = lab.title;
    let mut warnings = Vec::new();
    let mut gpu_minutes = 0_u32;
    let mut memory = Some(0_u32);
    for experiment in &lab.gpu_experiments {
        gpu_minutes += experiment.minutes;
        memory = match (memory, experiment.memory_mb) {
            (Some(most), Some(this)) => Some(most.max(this)),
            _ => None,
        };
    }
    let gpu_experiment = match lab.gpu_experiments.as_slice() {
        [only] => Some(only.id),
        _ => None,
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
    let batch = ctx.directory.batch(ctx.pool, request.cohort_id).await?;
    let students = batch.students;
    let enrolled = i64::from(batch.enrolled);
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
        memory_mb: memory,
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

pub(crate) fn alternatives(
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

pub(crate) async fn check_lab_access(
    ctx: Ctx<'_>,
    actor: Actor,
    request: &LabRequest,
) -> Result<(), PlannerError> {
    if !may_see_batch(ctx, actor, Some(request.cohort_id)).await? {
        return Err(PlannerError::Forbidden(
            "You can book labs only for batches you teach.".to_owned(),
        ));
    }
    if let Some(assignment) = request.assignment_id
        && ctx
            .directory
            .assignment_cohort(ctx.pool, assignment)
            .await?
            != Some(request.cohort_id)
    {
        return Err(PlannerError::Invalid(
            "That lab assignment belongs to another batch.".to_owned(),
        ));
    }
    Ok(())
}

struct LabInputs {
    settings: PlannerSettings,
    shape: LabShape,
    shares: Vec<String>,
    mode: ApprovalMode,
    threshold: u32,
    shaped: Shaped,
}

pub(crate) struct Window;

impl Window {
    pub(crate) fn window(request: &LabRequest) -> (OffsetDateTime, OffsetDateTime) {
        let weeks_count = request.repeat_weeks.max(1);
        (
            request.starts_at - Duration::days(1),
            request.starts_at + Duration::weeks(i64::from(weeks_count)) + Duration::days(15),
        )
    }
}

async fn lab_inputs(
    ctx: Ctx<'_>,
    actor: Actor,
    request: &LabRequest,
    now: OffsetDateTime,
) -> Result<LabInputs, PlannerError> {
    validate_lab(request)?;
    if request.starts_at < now - START_GRACE {
        return Err(PlannerError::Invalid(
            "This start time has already passed. Choose a later time.".to_owned(),
        ));
    }
    check_lab_access(ctx, actor, request).await?;
    let settings = settings(ctx).await?;
    let shape = lab_shape(ctx, request, &settings).await?;
    let shares = shares(ctx, &settings).await?;
    let (mode, threshold) = rule_for(ctx, actor.id, now).await?;
    let shaped = shaped(&shape, &request.plan, actor, settings.share_gb)?;
    Ok(LabInputs {
        settings,
        shape,
        shares,
        mode,
        threshold,
        shaped,
    })
}

fn refuse_bad_shape(request: &LabRequest, outcome: Outcome) -> Result<Outcome, PlannerError> {
    match &outcome.shape_error {
        Some(error) if !request.plan.is_automatic() => Err(PlannerError::Invalid(error.clone())),
        _ => Ok(outcome),
    }
}

fn beyond_the_gpus(shape: &LabShape, shares: &[String]) -> Option<&'static str> {
    if shape.too_much_memory {
        Some("The lab needs more GPU memory than one share holds.")
    } else if shape.gpu_minutes > 0 && shares.is_empty() {
        Some(NO_LAB_GPUS)
    } else {
        None
    }
}

fn plan_request(
    request: &LabRequest,
    inputs: &LabInputs,
    loaded: &Calendar,
) -> Result<Planned, PlannerError> {
    let LabInputs {
        settings,
        shape,
        shares,
        mode,
        threshold,
        shaped,
    } = inputs;
    let (mode, threshold) = (*mode, *threshold);
    let weeks_count = request.repeat_weeks.max(1);
    let mut calendar = loaded.clone();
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
            slots_per_student: shaped.slots,
            shares,
            ignore_blocks: false,
            shape: shaped.shape,
        };
        let outcome = refuse_bad_shape(
            request,
            plan::plan_lab(&input, &calendar, settings, threshold),
        )?;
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
                slots_per_student: u8::try_from(shaped.slots).unwrap_or(1),
                series_id,
                reason: String::new(),
            },
            outcome,
        });
    }
    let mut warnings = shape.warnings.clone();
    warnings.extend(shaped.memory_warning.clone());
    let decision = if let Some(reason) = beyond_the_gpus(shape, shares) {
        Decision::NeedsAdmin {
            reason: reason.to_owned(),
        }
    } else if let Some(failed) = first_failure {
        let options = alternatives(&failed, loaded, settings, threshold, shaped.slots);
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
        working_minutes: plan.map_or(0, |plan| plan.working_minutes),
        rows: plan.map(plan_rows).unwrap_or_default(),
    };
    Ok(Planned {
        preview,
        weeks,
        gpu_experiment: shape.gpu_experiment,
    })
}

pub async fn preview(
    ctx: Ctx<'_>,
    actor: Actor,
    request: &LabRequest,
    now: OffsetDateTime,
) -> Result<PlanPreview, PlannerError> {
    let inputs = lab_inputs(ctx, actor, request, now).await?;
    let (from, to) = Window::window(request);
    let mut connection = ctx.pool.acquire().await?;
    let calendar = load_calendar(&mut connection, from, to).await?;
    drop(connection);
    Ok(plan_request(request, &inputs, &calendar)?.preview)
}

pub async fn book_lab(
    ctx: Ctx<'_>,
    actor: Actor,
    request: &LabRequest,
    now: OffsetDateTime,
) -> Result<PlanPreview, PlannerError> {
    let inputs = lab_inputs(ctx, actor, request, now).await?;
    let (from, to) = Window::window(request);
    let mut transaction = locked_transaction(ctx.pool).await?;
    let calendar = load_calendar(&mut transaction, from, to).await?;
    let planned = plan_request(request, &inputs, &calendar)?;
    let confirmed = planned.preview.decision == Decision::Approved;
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
        if !request.plan.is_automatic() {
            save_overrides(
                &mut transaction,
                week.reservation.id,
                &request.plan,
                inputs.shaped.over_memory,
                actor.id,
                now,
            )
            .await?;
        }
        audit(
            &mut transaction,
            actor.id,
            &format!("/api/planner/reservations/{}", week.reservation.id),
            &booked_what(confirmed, &request.plan),
            now,
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(planned.preview)
}

fn booked_what(confirmed: bool, overrides: &PlanOverrides) -> String {
    let what = if confirmed { "booked" } else { "requested" };
    if overrides.is_automatic() {
        what.to_owned()
    } else {
        format!("{what} with plan {}", describe_overrides(overrides))
    }
}

pub(crate) fn describe_overrides(overrides: &PlanOverrides) -> String {
    let show = |value: Option<u32>| value.map_or_else(|| "auto".to_owned(), |v| v.to_string());
    let mut text = format!(
        "students per share {}, groups {}, turn {} min, changeover {} min, seat cap {}",
        show(overrides.students_per_share),
        show(overrides.groups),
        show(overrides.turn_minutes),
        show(overrides.changeover_minutes),
        show(overrides.seat_cap)
    );
    let reason = overrides.reason.trim();
    if !reason.is_empty() {
        text.push_str("; reason: ");
        text.push_str(reason);
    }
    text
}

pub(crate) async fn save_overrides(
    connection: &mut PgConnection,
    reservation: Uuid,
    overrides: &PlanOverrides,
    over_memory: bool,
    actor: Uuid,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    if overrides.is_automatic() {
        sqlx::query("DELETE FROM planner_lab_plans WHERE reservation_id = $1")
            .bind(reservation)
            .execute(&mut *connection)
            .await?;
        return Ok(());
    }
    let small = |value: Option<u32>| value.map(|v| i16::try_from(v).unwrap_or(i16::MAX));
    let int = |value: Option<u32>| value.map(signed);
    sqlx::query(
        "INSERT INTO planner_lab_plans (reservation_id, students_per_share, groups, turn_minutes, changeover_minutes, seat_cap, over_memory, reason, updated_by, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (reservation_id) DO UPDATE SET students_per_share = $2, groups = $3, turn_minutes = $4,
             changeover_minutes = $5, seat_cap = $6, over_memory = $7, reason = $8, updated_by = $9, updated_at = $10",
    )
    .bind(reservation)
    .bind(small(overrides.students_per_share))
    .bind(int(overrides.groups))
    .bind(int(overrides.turn_minutes))
    .bind(int(overrides.changeover_minutes))
    .bind(int(overrides.seat_cap))
    .bind(over_memory)
    .bind(overrides.reason.trim())
    .bind(actor)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

pub(crate) async fn stored_overrides(
    pool: &PgPool,
    reservation: Uuid,
) -> Result<PlanOverrides, PlannerError> {
    let row = sqlx::query(
        "SELECT students_per_share, groups, turn_minutes, changeover_minutes, seat_cap, reason
         FROM planner_lab_plans WHERE reservation_id = $1",
    )
    .bind(reservation)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(PlanOverrides::default());
    };
    let small: Option<i16> = row.try_get("students_per_share")?;
    let int = |name: &str| -> Result<Option<u32>, PlannerError> {
        Ok(row.try_get::<Option<i32>, _>(name)?.map(unsigned))
    };
    Ok(PlanOverrides {
        students_per_share: small.map(|v| u32::try_from(v).unwrap_or(0)),
        groups: int("groups")?,
        turn_minutes: int("turn_minutes")?,
        changeover_minutes: int("changeover_minutes")?,
        seat_cap: int("seat_cap")?,
        reason: row.try_get("reason")?,
    })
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

pub(crate) async fn insert_turns(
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

async fn practice_limit(
    connection: &mut PgConnection,
    actor: Actor,
    request: &PersonalRequest,
    settings: &PlannerSettings,
) -> Result<(), PlannerError> {
    let week = week_start(request.starts_at);
    let windows: Vec<(OffsetDateTime, OffsetDateTime)> = sqlx::query_as(
        "SELECT starts_at, ends_at FROM planner_reservations
         WHERE user_id = $1 AND kind = $4::planner_kind AND state IN ('requested', 'confirmed', 'finished')
           AND starts_at >= $2 AND starts_at < $3",
    )
    .bind(actor.id)
    .bind(week)
    .bind(week + Duration::weeks(1))
    .bind(text_of(&request.kind))
    .fetch_all(&mut *connection)
    .await?;
    let used: i64 = windows
        .iter()
        .map(|(from, to)| (*to - *from).whole_minutes())
        .sum();
    let used = u32::try_from(used).unwrap_or(u32::MAX);
    if used.saturating_add(request.minutes) > settings.practice_minutes_per_week {
        return Err(PlannerError::PracticeLimit(format!(
            "{} is limited to {} minutes a week; you have {} minutes left this week.",
            if request.kind == Kind::Practice {
                "Practice"
            } else {
                "Personal use"
            },
            settings.practice_minutes_per_week,
            settings.practice_minutes_per_week.saturating_sub(used)
        )));
    }
    Ok(())
}

async fn check_request(
    ctx: Ctx<'_>,
    actor: Actor,
    request: &PersonalRequest,
    settings: &PlannerSettings,
    now: OffsetDateTime,
) -> Result<(), PlannerError> {
    let pool = ctx.pool;
    if request.starts_at < now
        || request.starts_at > now + Duration::days(i64::from(settings.request_horizon_days))
    {
        return Err(PlannerError::Invalid(format!(
            "Ask for a time between now and {} days ahead.",
            settings.request_horizon_days
        )));
    }
    let keys = ctx.directory.role_keys(pool, actor.id, now).await?;
    let staff = actor.manager || keys.iter().any(|key| key != "student");
    if request.kind == Kind::Personal && !staff {
        return Err(PlannerError::Forbidden(
            "Students ask for practice time; a catch-up session is arranged with an administrator."
                .to_owned(),
        ));
    }
    Ok(())
}

pub async fn request(
    ctx: Ctx<'_>,
    actor: Actor,
    request: &PersonalRequest,
    now: OffsetDateTime,
) -> Result<Reservation, PlannerError> {
    let pool = ctx.pool;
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
    let settings = settings(ctx).await?;
    let ends_at = plan::ends(request.starts_at, request.minutes);
    check_request(ctx, actor, request, &settings, now).await?;
    let (mode, _) = rule_for(ctx, actor.id, now).await?;
    let shares = shares(ctx, &settings).await?;
    let mut transaction = locked_transaction(pool).await?;
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM planner_reservations
         WHERE requested_by = $1 AND kind IN ('practice', 'personal', 'catch_up')
           AND state IN ('requested', 'confirmed') AND ends_at > $2",
    )
    .bind(actor.id)
    .bind(now)
    .fetch_one(&mut *transaction)
    .await?;
    if !actor.manager && open >= i64::from(settings.max_open_requests) {
        return Err(PlannerError::Conflict(format!(
            "You already have {open} open requests; wait for one to pass or cancel one first."
        )));
    }
    if matches!(request.kind, Kind::Practice | Kind::Personal) {
        practice_limit(&mut transaction, actor, request, &settings).await?;
    }
    let calendar = load_calendar(&mut transaction, request.starts_at, ends_at).await?;
    let turn = personal_turn(
        &calendar,
        &shares,
        actor.id,
        request.starts_at,
        ends_at,
        false,
    );
    let automatic =
        mode == ApprovalMode::Automatic && (request.kind != Kind::CatchUp || actor.manager);
    let confirmed = turn.is_some() && automatic;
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
    ctx: Ctx<'_>,
    actor: Actor,
    request: &BlockRequest,
    now: OffsetDateTime,
) -> Result<Reservation, PlannerError> {
    let pool = ctx.pool;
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
    let mut transaction = locked_transaction(pool).await?;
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
    ctx: Ctx<'_>,
    actor: Actor,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<Reservation>, PlannerError> {
    let pool = ctx.pool;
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
    let mut shown = Vec::with_capacity(rows.len());
    for row in &rows {
        let stored = reservation_of(row)?;
        let mut reservation = stored.reservation;
        let own = stored.requested_by == actor.id || reservation.user_id == Some(actor.id);
        if !own && !may_see_batch(ctx, actor, reservation.cohort_id).await? {
            reservation.user_id = None;
            reservation.reason = String::new();
            if matches!(
                reservation.kind,
                Kind::Practice | Kind::Personal | Kind::CatchUp
            ) {
                "Busy".clone_into(&mut reservation.title);
            }
        }
        shown.push(reservation);
    }
    Ok(shown)
}

pub(crate) async fn stored(ctx: Ctx<'_>, id: Uuid) -> Result<Stored, PlannerError> {
    let pool = ctx.pool;
    let row = sqlx::query(&format!(
        "SELECT {RESERVATION_COLUMNS} FROM planner_reservations WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| PlannerError::NotFound("There is no such reservation.".to_owned()))?;
    reservation_of(&row)
}

pub(crate) async fn stored_for_update(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<Stored, PlannerError> {
    let row = sqlx::query(&format!(
        "SELECT {RESERVATION_COLUMNS} FROM planner_reservations WHERE id = $1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| PlannerError::NotFound("There is no such reservation.".to_owned()))?;
    reservation_of(&row)
}

pub async fn turns(ctx: Ctx<'_>, actor: Actor, id: Uuid) -> Result<Vec<Turn>, PlannerError> {
    let pool = ctx.pool;
    let current = stored(ctx, id).await?;
    let everyone = current.requested_by == actor.id
        || may_see_batch(ctx, actor, current.reservation.cohort_id).await?;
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
        .filter(|turn: &Result<Turn, PlannerError>| {
            everyone
                || turn
                    .as_ref()
                    .map_or(true, |turn| turn.user_id == Some(actor.id))
        })
        .collect()
}

struct ApproveInputs {
    settings: PlannerSettings,
    shares: Vec<String>,
    lab: Option<(LabRequest, LabShape, Shaped)>,
}

async fn approve_inputs(ctx: Ctx<'_>, current: &Stored) -> Result<ApproveInputs, PlannerError> {
    let settings = settings(ctx).await?;
    let shares = shares(ctx, &settings).await?;
    let reservation = &current.reservation;
    let lab = if reservation.kind == Kind::Lab {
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
            plan: stored_overrides(ctx.pool, current.reservation.id).await?,
        };
        let shape = lab_shape(ctx, &request, &settings).await?;
        let trusted = Actor {
            id: current.requested_by,
            manager: true,
        };
        let shaped = shaped(&shape, &request.plan, trusted, settings.share_gb)?;
        Some((request, shape, shaped))
    } else {
        None
    };
    Ok(ApproveInputs {
        settings,
        shares,
        lab,
    })
}

async fn approve(
    transaction: &mut PgConnection,
    id: Uuid,
    current: &Stored,
    decision: &DecideRequest,
    reason: &str,
    inputs: &ApproveInputs,
) -> Result<(), PlannerError> {
    let ApproveInputs {
        settings,
        shares,
        lab,
    } = inputs;
    let reservation = &current.reservation;
    let calendar = load_calendar(
        &mut *transaction,
        reservation.starts_at,
        reservation.ends_at,
    )
    .await?;
    if decision.override_blocks {
        sqlx::query("UPDATE planner_reservations SET override = true, reason = $2 WHERE id = $1")
            .bind(id)
            .bind(reason)
            .execute(&mut *transaction)
            .await?;
    }
    if let Some((request, shape, shaped)) = lab {
        if shape.gpu_minutes > 0 && shares.is_empty() {
            return Err(PlannerError::Conflict(NO_LAB_GPUS.to_owned()));
        }
        let input = LabInput {
            students: &shape.students,
            starts_at: request.starts_at,
            minutes: request.minutes,
            gpu_minutes: shape.gpu_minutes,
            slots_per_student: shaped.slots,
            shares,
            ignore_blocks: decision.override_blocks,
            shape: shaped.shape,
        };
        let outcome = plan::plan_lab(&input, &calendar, settings, 100);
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
            shares,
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
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    decision: &DecideRequest,
    now: OffsetDateTime,
) -> Result<Reservation, PlannerError> {
    let pool = ctx.pool;
    let current = stored(ctx, id).await?;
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
    let inputs = if decision.approve {
        Some(approve_inputs(ctx, &current).await?)
    } else {
        None
    };
    let mut transaction = locked_transaction(pool).await?;
    if locked_state(&mut transaction, id).await? != State::Requested {
        return Err(PlannerError::Conflict(
            "This request was decided or cancelled meanwhile.".to_owned(),
        ));
    }
    if let Some(inputs) = &inputs {
        approve(&mut transaction, id, &current, decision, reason, inputs).await?;
    }
    sqlx::query(
        "UPDATE planner_reservations SET state = $2::planner_state, decided_by = $3, decided_at = $4,
                reason = CASE WHEN $5 = '' THEN reason ELSE $5 END, updated_at = $4
         WHERE id = $1 AND state = 'requested'",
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
    Ok(stored(ctx, id).await?.reservation)
}

pub async fn cancel(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    reason: &str,
    now: OffsetDateTime,
) -> Result<Cancelled, PlannerError> {
    let pool = ctx.pool;
    let current = stored(ctx, id).await?;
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
    let people: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM planner_turns WHERE reservation_id = $1 AND user_id IS NOT NULL
         UNION SELECT user_id FROM planner_group_members WHERE reservation_id = $1
         UNION SELECT user_id FROM planner_reservations WHERE id = $1 AND user_id IS NOT NULL",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    let emails = ctx.directory.emails(pool, &people).await?;
    let mut people = people;
    if !people.contains(&current.requested_by) && current.requested_by != actor.id {
        people.push(current.requested_by);
    }
    let mut transaction = pool.begin().await?;
    let state = locked_state(&mut transaction, id).await?;
    if !matches!(state, State::Requested | State::Confirmed) {
        return Err(PlannerError::Conflict(
            "This reservation is already closed.".to_owned(),
        ));
    }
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
         WHERE id = $1 AND state IN ('requested', 'confirmed')",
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
        reservation: stored(ctx, id).await?.reservation,
        emails,
        people,
    })
}

pub async fn requested_by(ctx: Ctx<'_>, id: Uuid) -> Result<Uuid, PlannerError> {
    Ok(stored(ctx, id).await?.requested_by)
}

pub async fn booked_during(
    ctx: Ctx<'_>,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<Uuid>, PlannerError> {
    let people: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT requested_by FROM planner_reservations
         WHERE kind <> 'block' AND state IN ('requested', 'confirmed')
           AND tstzrange(starts_at, ends_at) && tstzrange($1, $2)",
    )
    .bind(from)
    .bind(to)
    .fetch_all(ctx.pool)
    .await?;
    Ok(people)
}

const LOCK_ATTEMPTS: u32 = 3;

pub(crate) async fn locked_transaction(
    pool: &PgPool,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, PlannerError> {
    let mut attempt = 1;
    loop {
        let mut transaction = pool.begin().await?;
        sqlx::query("SET LOCAL lock_timeout = '4s'")
            .execute(&mut *transaction)
            .await?;
        match sqlx::query("SELECT pg_advisory_xact_lock(hashtext('planner_calendar'))")
            .execute(&mut *transaction)
            .await
            .map_err(PlannerError::from)
        {
            Ok(_) => return Ok(transaction),
            Err(PlannerError::Busy(_)) if attempt < LOCK_ATTEMPTS => {
                drop(transaction);
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

pub(crate) async fn locked_state(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<State, PlannerError> {
    let state: Option<String> =
        sqlx::query_scalar("SELECT state::text FROM planner_reservations WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *connection)
            .await?;
    enum_text(
        &state.ok_or_else(|| PlannerError::NotFound("There is no such reservation.".to_owned()))?,
    )
}

pub(crate) async fn may_see_batch(
    ctx: Ctx<'_>,
    actor: Actor,
    cohort: Option<Uuid>,
) -> Result<bool, PlannerError> {
    if actor.manager {
        return Ok(true);
    }
    match cohort {
        Some(cohort) => Ok(ctx.directory.teaches(ctx.pool, actor.id, cohort).await?),
        None => Ok(false),
    }
}

pub(crate) async fn audit(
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

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PracticeSummary {
    pub week_minutes: u32,
    pub used_minutes: u32,
    pub remaining_minutes: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub week_starts_at: OffsetDateTime,
    pub requests: Vec<Reservation>,
}

pub async fn practice(
    ctx: Ctx<'_>,
    actor: Actor,
    now: OffsetDateTime,
) -> Result<PracticeSummary, PlannerError> {
    let settings = settings(ctx).await?;
    let week = week_start(now);
    let windows: Vec<(OffsetDateTime, OffsetDateTime)> = sqlx::query_as(
        "SELECT starts_at, ends_at FROM planner_reservations
         WHERE user_id = $1 AND kind = 'practice' AND state IN ('requested', 'confirmed', 'finished')
           AND starts_at >= $2 AND starts_at < $3",
    )
    .bind(actor.id)
    .bind(week)
    .bind(week + Duration::weeks(1))
    .fetch_all(ctx.pool)
    .await?;
    let used: i64 = windows
        .iter()
        .map(|(from, to)| (*to - *from).whole_minutes())
        .sum();
    let used = u32::try_from(used).unwrap_or(u32::MAX);
    let rows = sqlx::query(&format!(
        "SELECT {RESERVATION_COLUMNS} FROM planner_reservations
         WHERE requested_by = $1 AND kind IN ('practice', 'personal', 'catch_up') AND ends_at > $2
         ORDER BY starts_at DESC, created_at DESC LIMIT 50"
    ))
    .bind(actor.id)
    .bind(now - Duration::days(30))
    .fetch_all(ctx.pool)
    .await?;
    let requests = rows
        .iter()
        .map(|row| reservation_of(row).map(|stored| stored.reservation))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PracticeSummary {
        week_minutes: settings.practice_minutes_per_week,
        used_minutes: used,
        remaining_minutes: settings.practice_minutes_per_week.saturating_sub(used),
        week_starts_at: week,
        requests,
    })
}
