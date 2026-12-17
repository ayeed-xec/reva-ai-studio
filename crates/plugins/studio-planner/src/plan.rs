use std::collections::BTreeSet;

use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::capacity::{self, Fit, SLOTS_PER_SHARE, Shape};
use crate::settings::PlannerSettings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusyTurn {
    pub share_id: String,
    pub slot: u8,
    pub user_id: Option<Uuid>,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calendar {
    pub turns: Vec<BusyTurn>,
    pub blocks: Vec<(OffsetDateTime, OffsetDateTime)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seat {
    pub share_id: String,
    pub first_slot: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedTurn {
    pub group: u32,
    pub user_id: Uuid,
    pub share_id: String,
    pub slot: u8,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabPlan {
    pub groups: Vec<Vec<Uuid>>,
    pub turns: Vec<PlannedTurn>,
    pub seats: u32,
    pub turn_minutes: u32,
    pub working_minutes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabInput<'a> {
    pub students: &'a [Uuid],
    pub starts_at: OffsetDateTime,
    pub minutes: u32,
    pub gpu_minutes: u32,
    pub slots_per_student: u32,
    pub shares: &'a [String],
    pub ignore_blocks: bool,
    pub shape: Shape,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub plan: Option<LabPlan>,
    pub fit: Fit,
    pub blocked: bool,
    pub busy_students: bool,
    pub seats: u32,
    pub needed: u32,
    pub offered: u32,
    pub per_student: u32,
    pub shape_error: Option<String>,
}

impl Outcome {
    pub fn fits(&self) -> bool {
        self.fit == Fit::Fits && self.plan.is_some() && !self.blocked && !self.busy_students
    }
}

pub fn ends(starts_at: OffsetDateTime, minutes: u32) -> OffsetDateTime {
    starts_at + Duration::minutes(i64::from(minutes))
}

fn overlaps(a: (OffsetDateTime, OffsetDateTime), b: (OffsetDateTime, OffsetDateTime)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

impl Calendar {
    pub fn blocked(&self, from: OffsetDateTime, to: OffsetDateTime) -> bool {
        self.blocks.iter().any(|block| overlaps(*block, (from, to)))
    }

    pub fn busy_slots(&self, from: OffsetDateTime, to: OffsetDateTime) -> BTreeSet<(String, u8)> {
        self.turns
            .iter()
            .filter(|turn| overlaps((turn.starts_at, turn.ends_at), (from, to)))
            .map(|turn| (turn.share_id.clone(), turn.slot))
            .collect()
    }

    pub fn student_busy(&self, user: Uuid, from: OffsetDateTime, to: OffsetDateTime) -> bool {
        self.turns.iter().any(|turn| {
            turn.user_id == Some(user) && overlaps((turn.starts_at, turn.ends_at), (from, to))
        })
    }

    pub fn free_seats(
        &self,
        shares: &[String],
        slots_per_student: u32,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Vec<Seat> {
        let busy = self.busy_slots(from, to);
        let width = slots_per_student.clamp(1, SLOTS_PER_SHARE);
        let mut seats = Vec::new();
        for share in shares {
            let mut first = 0;
            while first + width <= SLOTS_PER_SHARE {
                let free = (first..first + width)
                    .all(|slot| !busy.contains(&(share.clone(), slot_u8(slot))));
                if free {
                    seats.push(Seat {
                        share_id: share.clone(),
                        first_slot: slot_u8(first),
                    });
                }
                first += width;
            }
        }
        seats
    }

    pub fn add(&mut self, turns: &[PlannedTurn]) {
        self.turns.extend(turns.iter().map(|turn| BusyTurn {
            share_id: turn.share_id.clone(),
            slot: turn.slot,
            user_id: Some(turn.user_id),
            starts_at: turn.starts_at,
            ends_at: turn.ends_at,
        }));
    }
}

fn slot_u8(slot: u32) -> u8 {
    u8::try_from(slot).unwrap_or(u8::MAX)
}

pub fn per_student_minutes(gpu_minutes: u32, settings: &PlannerSettings) -> u32 {
    capacity::gpu_minutes_needed(1, gpu_minutes, settings)
}

fn nothing_to_plan(blocked: bool) -> Outcome {
    Outcome {
        plan: Some(LabPlan {
            groups: Vec::new(),
            turns: Vec::new(),
            seats: 0,
            turn_minutes: 0,
            working_minutes: 0,
        }),
        fit: Fit::Fits,
        blocked,
        busy_students: false,
        seats: 0,
        needed: 0,
        offered: 0,
        per_student: 0,
        shape_error: None,
    }
}

pub fn plan_lab(
    input: &LabInput<'_>,
    calendar: &Calendar,
    settings: &PlannerSettings,
    threshold_percent: u32,
) -> Outcome {
    let ends_at = ends(input.starts_at, input.minutes);
    let students = u32::try_from(input.students.len()).unwrap_or(u32::MAX);
    let blocked = !input.ignore_blocks && calendar.blocked(input.starts_at, ends_at);
    let per_student = per_student_minutes(input.gpu_minutes, settings);
    let needed = capacity::gpu_minutes_needed(students, input.gpu_minutes, settings);
    if input.gpu_minutes == 0 || students == 0 {
        return nothing_to_plan(blocked);
    }
    let seats = calendar.free_seats(
        input.shares,
        input.slots_per_student,
        input.starts_at,
        ends_at,
    );
    let available = u32::try_from(seats.len()).unwrap_or(u32::MAX);
    let rotation = capacity::shaped_rotation(
        students,
        input.minutes,
        available,
        settings.changeover_minutes,
        input.shape,
    );
    let rotation = match rotation {
        Ok(rotation) => rotation,
        Err(error) => {
            return Outcome {
                plan: None,
                fit: Fit::OverThreshold,
                blocked,
                busy_students: false,
                seats: available,
                needed,
                offered: capacity::gpu_minutes_offered(available, input.minutes),
                per_student,
                shape_error: Some(error.to_string()),
            };
        }
    };
    let count = rotation.seats;
    let offered = capacity::gpu_minutes_offered(count, input.minutes);
    let mut fit = capacity::fits(needed, offered, threshold_percent);
    if rotation.working_minutes < per_student {
        fit = Fit::OverThreshold;
    }
    let groups_count = rotation.groups as usize;
    let mut groups: Vec<Vec<Uuid>> = vec![Vec::new(); groups_count];
    let mut turns = Vec::new();
    let mut busy_students = false;
    for (index, student) in input.students.iter().enumerate() {
        let group = index % groups_count;
        let seat = &seats[index / groups_count];
        groups[group].push(*student);
        let group_u32 = u32::try_from(group).unwrap_or(u32::MAX);
        let starts_at =
            input.starts_at + Duration::minutes(i64::from(group_u32 * rotation.turn_minutes));
        let turn_ends = ends(starts_at, rotation.working_minutes);
        if calendar.student_busy(*student, starts_at, turn_ends) {
            busy_students = true;
        }
        for offset in 0..input.slots_per_student.clamp(1, SLOTS_PER_SHARE) {
            turns.push(PlannedTurn {
                group: group_u32 + 1,
                user_id: *student,
                share_id: seat.share_id.clone(),
                slot: seat.first_slot + slot_u8(offset),
                starts_at,
                ends_at: turn_ends,
            });
        }
    }
    Outcome {
        plan: Some(LabPlan {
            groups,
            turns,
            seats: count,
            turn_minutes: rotation.turn_minutes,
            working_minutes: rotation.working_minutes,
        }),
        fit,
        blocked,
        busy_students,
        seats: count,
        needed,
        offered,
        per_student,
        shape_error: None,
    }
}

pub fn longer_lab(
    input: &LabInput<'_>,
    calendar: &Calendar,
    settings: &PlannerSettings,
    threshold_percent: u32,
) -> Option<u32> {
    (1..=8)
        .map(|step| input.minutes + step * 30)
        .find(|minutes| {
            let longer = LabInput {
                minutes: *minutes,
                ..input.clone()
            };
            plan_lab(&longer, calendar, settings, threshold_percent).fits()
        })
}

pub fn other_times(
    input: &LabInput<'_>,
    calendar: &Calendar,
    settings: &PlannerSettings,
    threshold_percent: u32,
    wanted: usize,
) -> Vec<OffsetDateTime> {
    (1..=14 * 24)
        .map(|hours| input.starts_at + Duration::hours(hours))
        .filter(|starts_at| {
            let moved = LabInput {
                starts_at: *starts_at,
                ..input.clone()
            };
            plan_lab(&moved, calendar, settings, threshold_percent).fits()
        })
        .take(wanted)
        .collect()
}
