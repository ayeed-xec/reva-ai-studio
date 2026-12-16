use std::collections::BTreeMap;

use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::capacity::{self, Fit, Shape};
use crate::contract::{
    Alternative, AutomaticPlan, Decision, Kind, LabPlanView, LabRequest, PlanOverrides, PlanRow,
    State,
};
use crate::error::PlannerError;
use crate::plan::{self, Calendar, LabInput, Outcome};
use crate::settings::PlannerSettings;
use crate::store::{
    self, Actor, Ctx, LabShape, Shaped, Stored, Window, alternatives, audit, describe_overrides,
    insert_turns, lab_shape, load_calendar_without, locked_state, locked_transaction,
    may_see_batch, save_overrides, signed, stored, stored_overrides,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub user: Uuid,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub view: LabPlanView,
    pub moved: Vec<Moved>,
}

struct Loaded {
    current: Stored,
    request: LabRequest,
    shape: LabShape,
    settings: PlannerSettings,
    shares: Vec<String>,
    threshold: u32,
}

async fn load(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<Loaded, PlannerError> {
    let current = stored(ctx, id).await?;
    if current.reservation.kind != Kind::Lab {
        return Err(PlannerError::Invalid(
            "Only a lab booking has a group plan.".to_owned(),
        ));
    }
    if !may_see_batch(ctx, actor, current.reservation.cohort_id).await? {
        return Err(PlannerError::Forbidden(
            "You can plan only labs for batches you teach.".to_owned(),
        ));
    }
    let (lab_id, lab_version) = current
        .lab
        .ok_or_else(|| PlannerError::Conflict("This lab booking has no lab recorded.".to_owned()))?;
    let reservation = &current.reservation;
    let request = LabRequest {
        cohort_id: reservation.cohort_id.unwrap_or_default(),
        assignment_id: reservation.assignment_id,
        lab_id,
        lab_version,
        starts_at: reservation.starts_at,
        minutes: lab_minutes(reservation.starts_at, reservation.ends_at),
        repeat_weeks: 1,
        plan: PlanOverrides::default(),
    };
    let settings = store::settings(ctx).await?;
    let shape = lab_shape(ctx, &request, &settings).await?;
    let shares = store::shares(ctx, &settings).await?;
    let (_, threshold) = store::rule_for(ctx, actor.id, now).await?;
    Ok(Loaded {
        current,
        request,
        shape,
        settings,
        shares,
        threshold,
    })
}

fn lab_minutes(from: OffsetDateTime, to: OffsetDateTime) -> u32 {
    u32::try_from((to - from).whole_minutes()).unwrap_or(0)
}

struct Computed {
    view: LabPlanView,
    outcome: Outcome,
    shaped: Shaped,
}

fn input<'a>(loaded: &'a Loaded, slots: u32, shape: Shape) -> LabInput<'a> {
    LabInput {
        students: &loaded.shape.students,
        starts_at: loaded.request.starts_at,
        minutes: loaded.request.minutes,
        gpu_minutes: loaded.shape.gpu_minutes,
        slots_per_student: slots,
        shares: &loaded.shares,
        ignore_blocks: loaded.current.overridden,
        shape,
    }
}

fn compute(
    loaded: &Loaded,
    overrides: &PlanOverrides,
    actor: Actor,
    calendar: &Calendar,
    strict: bool,
    now: OffsetDateTime,
) -> Result<Computed, PlannerError> {
    let shaped = store::shaped(&loaded.shape, overrides, actor, loaded.settings.share_gb)?;
    let proposed = input(loaded, shaped.slots, shaped.shape);
    let outcome = plan::plan_lab(&proposed, calendar, &loaded.settings, loaded.threshold);
    let mut warnings = loaded.shape.warnings.clone();
    if let Some(error) = &outcome.shape_error {
        if strict {
            return Err(PlannerError::Invalid(error.clone()));
        }
        warnings.push(error.clone());
    }
    let automatic_input = input(loaded, loaded.shape.slots, Shape::default());
    let automatic = plan::plan_lab(
        &automatic_input,
        calendar,
        &loaded.settings,
        loaded.threshold,
    );
    let automatic_plan = automatic.plan.as_ref();
    let decision = if outcome.fits() {
        Decision::Approved
    } else {
        if outcome.blocked {
            warnings.push("Part of this time is blocked by an administrator.".to_owned());
        }
        if outcome.busy_students {
            warnings.push("Some students already hold a GPU turn at this time.".to_owned());
        }
        if outcome.fit == Fit::OverThreshold && outcome.plan.is_some() {
            warnings.push(format!(
                "Students need {} GPU minutes but this plan offers {} at the {}% limit.",
                outcome.needed, outcome.offered, loaded.threshold
            ));
        }
        Decision::Alternatives {
            options: alternatives(
                &proposed,
                calendar,
                &loaded.settings,
                loaded.threshold,
                shaped.slots,
            ),
        }
    };
    let plan = outcome.plan.as_ref();
    let reservation = &loaded.current.reservation;
    let view = LabPlanView {
        reservation_id: reservation.id,
        title: reservation.title.clone(),
        starts_at: reservation.starts_at,
        lab_minutes: loaded.request.minutes,
        students: u32::try_from(loaded.shape.students.len()).unwrap_or(0),
        started: now >= reservation.starts_at,
        overrides: overrides.clone(),
        automatic: AutomaticPlan {
            students_per_share: capacity::students_per_share(loaded.shape.slots),
            groups: automatic_plan.map_or(0, |plan| u32::try_from(plan.groups.len()).unwrap_or(0)),
            turn_minutes: automatic_plan.map_or(0, |plan| plan.turn_minutes),
            changeover_minutes: loaded.settings.changeover_minutes,
            seats: automatic.seats,
        },
        students_per_share: capacity::students_per_share(shaped.slots),
        groups: plan.map_or(0, |plan| u32::try_from(plan.groups.len()).unwrap_or(0)),
        turn_minutes: plan.map_or(0, |plan| plan.turn_minutes),
        working_minutes: plan.map_or(0, |plan| plan.working_minutes),
        changeover_minutes: overrides
            .changeover_minutes
            .unwrap_or(loaded.settings.changeover_minutes),
        seats: outcome.seats,
        gpu_minutes_per_student: outcome.per_student,
        gpu_minutes_needed: outcome.needed,
        gpu_minutes_offered: outcome.offered,
        rows: plan.map(store::plan_rows).unwrap_or_default(),
        decision,
        memory_warning: shaped.memory_warning.clone(),
        needs_reason: shaped.over_memory,
        may_pack: actor.manager,
        warnings,
    };
    Ok(Computed {
        view,
        outcome,
        shaped,
    })
}

async fn booked_rows(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<Vec<PlanRow>, PlannerError> {
    let rows = sqlx::query(
        "SELECT planner_groups.number, min(planner_turns.starts_at) AS starts_at, max(planner_turns.ends_at) AS ends_at,
                count(DISTINCT planner_turns.user_id) AS students
         FROM planner_turns JOIN planner_groups ON planner_groups.id = planner_turns.group_id
         WHERE planner_turns.reservation_id = $1 AND planner_turns.state <> 'cancelled'
         GROUP BY planner_groups.number ORDER BY planner_groups.number",
    )
    .bind(id)
    .fetch_all(&mut *connection)
    .await?;
    rows.iter()
        .map(|row| {
            let starts_at: OffsetDateTime = row.try_get("starts_at")?;
            let ends_at: OffsetDateTime = row.try_get("ends_at")?;
            let number: i32 = row.try_get("number")?;
            let students: i64 = row.try_get("students")?;
            Ok(PlanRow {
                group: store::unsigned(number),
                starts_at,
                ends_at,
                working_minutes: lab_minutes(starts_at, ends_at),
                students: u32::try_from(students).unwrap_or(0),
            })
        })
        .collect()
}

pub async fn lab_plan(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<LabPlanView, PlannerError> {
    let loaded = load(ctx, actor, id, now).await?;
    let overrides = stored_overrides(ctx.pool, id).await?;
    let (from, to) = Window::window(&loaded.request);
    let mut connection = ctx.pool.acquire().await?;
    let calendar = load_calendar_without(&mut connection, from, to, Some(id)).await?;
    let trusted = Actor {
        manager: true,
        ..actor
    };
    let mut computed = compute(&loaded, &overrides, trusted, &calendar, false, now)?;
    computed.view.may_pack = actor.manager;
    let booked = booked_rows(&mut connection, id).await?;
    if !booked.is_empty() {
        computed.view.rows = booked;
    }
    Ok(computed.view)
}

pub async fn preview_plan(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    overrides: &PlanOverrides,
    now: OffsetDateTime,
) -> Result<LabPlanView, PlannerError> {
    let loaded = load(ctx, actor, id, now).await?;
    let (from, to) = Window::window(&loaded.request);
    let mut connection = ctx.pool.acquire().await?;
    let calendar = load_calendar_without(&mut connection, from, to, Some(id)).await?;
    Ok(compute(&loaded, overrides, actor, &calendar, true, now)?.view)
}

fn options_text(decision: &Decision) -> String {
    let Decision::Alternatives { options } = decision else {
        return String::new();
    };
    let named: Vec<String> = options
        .iter()
        .filter_map(|option| match option {
            Alternative::OtherTime { starts_at } => starts_at
                .format(&Rfc3339)
                .ok()
                .map(|at| format!("start at {at}")),
            Alternative::LongerLab { minutes } => Some(format!("a {minutes} minute lab")),
            Alternative::SmallerGroups { students_per_share } => {
                Some(format!("{students_per_share} students per share"))
            }
            Alternative::AskAdmin => None,
        })
        .collect();
    if named.is_empty() {
        String::new()
    } else {
        format!(" Try instead: {}.", named.join("; "))
    }
}

async fn first_turns(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<BTreeMap<Uuid, (OffsetDateTime, OffsetDateTime)>, PlannerError> {
    let rows = sqlx::query(
        "SELECT user_id, min(starts_at) AS starts_at, min(ends_at) AS ends_at FROM planner_turns
         WHERE reservation_id = $1 AND user_id IS NOT NULL AND state <> 'cancelled'
         GROUP BY user_id",
    )
    .bind(id)
    .fetch_all(&mut *connection)
    .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("user_id")?,
                (row.try_get("starts_at")?, row.try_get("ends_at")?),
            ))
        })
        .collect()
}

pub async fn save_plan(
    ctx: Ctx<'_>,
    actor: Actor,
    id: Uuid,
    overrides: &PlanOverrides,
    now: OffsetDateTime,
) -> Result<Saved, PlannerError> {
    let loaded = load(ctx, actor, id, now).await?;
    let (from, to) = Window::window(&loaded.request);
    let mut transaction = locked_transaction(ctx.pool).await?;
    let state = locked_state(&mut transaction, id).await?;
    if !matches!(state, State::Requested | State::Confirmed) {
        return Err(PlannerError::Conflict(
            "Only a requested or confirmed lab can be re-planned.".to_owned(),
        ));
    }
    if now >= loaded.current.reservation.starts_at {
        return Err(PlannerError::Conflict(
            "This lab has started. Use the live class tools to change turns.".to_owned(),
        ));
    }
    let calendar = load_calendar_without(&mut transaction, from, to, Some(id)).await?;
    let computed = compute(&loaded, overrides, actor, &calendar, true, now)?;
    let mut moved = Vec::new();
    if state == State::Confirmed {
        let plan = computed
            .outcome
            .plan
            .as_ref()
            .filter(|_| computed.outcome.fits())
            .ok_or_else(|| {
                PlannerError::Conflict(format!(
                    "The new plan does not fit, so the lab keeps its current turns.{}",
                    options_text(&computed.view.decision)
                ))
            })?;
        let before = first_turns(&mut transaction, id).await?;
        sqlx::query("DELETE FROM planner_turns WHERE reservation_id = $1")
            .bind(id)
            .execute(&mut *transaction)
            .await?;
        sqlx::query("DELETE FROM planner_groups WHERE reservation_id = $1")
            .bind(id)
            .execute(&mut *transaction)
            .await?;
        insert_turns(
            &mut transaction,
            id,
            &plan.turns,
            loaded.shape.gpu_experiment,
        )
        .await?;
        let after = first_turns(&mut transaction, id).await?;
        for (user, turn) in &after {
            if before.get(user) != Some(turn) {
                moved.push(Moved {
                    user: *user,
                    starts_at: turn.0,
                    ends_at: turn.1,
                });
            }
        }
    }
    sqlx::query(
        "UPDATE planner_reservations SET gpu_minutes_needed = $2, gpu_minutes_offered = $3,
                slots_per_student = $4, updated_at = $5 WHERE id = $1",
    )
    .bind(id)
    .bind(signed(computed.outcome.needed))
    .bind(signed(computed.outcome.offered))
    .bind(i16::try_from(computed.shaped.slots).unwrap_or(1))
    .bind(now)
    .execute(&mut *transaction)
    .await?;
    save_overrides(
        &mut transaction,
        id,
        overrides,
        computed.shaped.over_memory,
        actor.id,
        now,
    )
    .await?;
    audit(
        &mut transaction,
        actor.id,
        &format!("/api/planner/reservations/{id}/plan"),
        &format!(
            "lab plan changed{}: {}",
            if computed.shaped.over_memory {
                " over measured memory"
            } else {
                ""
            },
            describe_overrides(overrides)
        ),
        now,
    )
    .await?;
    transaction.commit().await?;
    Ok(Saved {
        view: computed.view,
        moved,
    })
}
