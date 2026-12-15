use serde::{Deserialize, Serialize};

use crate::settings::PlannerSettings;

pub const SLOTS_PER_SHARE: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rotation {
    pub seats: u32,
    pub groups: u32,
    pub turn_minutes: u32,
    pub working_minutes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    Fits,
    OverThreshold,
    TooMuchMemory,
}

pub fn slots_per_student(measured_memory_mb: u32, settings: &PlannerSettings) -> Option<u32> {
    let with_margin = u64::from(measured_memory_mb)
        * u64::from(settings.memory_margin_percent.saturating_add(100))
        / 100;
    let share_mb = u64::from(settings.share_gb) * 1024;
    [1_u32, 2, 4]
        .into_iter()
        .find(|slots| with_margin * u64::from(SLOTS_PER_SHARE) <= share_mb * u64::from(*slots))
}

pub fn seats(shares: u32, slots_per_student: u32) -> u32 {
    if slots_per_student == 0 {
        return 0;
    }
    shares.saturating_mul(SLOTS_PER_SHARE) / slots_per_student
}

pub fn rotation(
    students: u32,
    lab_minutes: u32,
    seats: u32,
    changeover_minutes: u32,
) -> Option<Rotation> {
    if students == 0 || seats == 0 || lab_minutes == 0 {
        return None;
    }
    let groups = students.div_ceil(seats);
    let turn_minutes = lab_minutes / groups;
    if turn_minutes <= changeover_minutes {
        return None;
    }
    Some(Rotation {
        seats,
        groups,
        turn_minutes,
        working_minutes: turn_minutes - changeover_minutes,
    })
}

pub fn gpu_minutes_needed(
    students: u32,
    experiment_minutes: u32,
    settings: &PlannerSettings,
) -> u32 {
    let per_student =
        u64::from(experiment_minutes) * u64::from(settings.time_margin_percent.saturating_add(100));
    u32::try_from((u64::from(students) * per_student).div_ceil(100)).unwrap_or(u32::MAX)
}

pub fn gpu_minutes_offered(seats: u32, lab_minutes: u32) -> u32 {
    seats.saturating_mul(lab_minutes)
}

pub fn fits(needed: u32, offered: u32, threshold_percent: u32) -> Fit {
    if u64::from(needed) * 100 <= u64::from(offered) * u64::from(threshold_percent) {
        Fit::Fits
    } else {
        Fit::OverThreshold
    }
}

pub fn check(
    students: u32,
    lab_minutes: u32,
    gpu_experiment_minutes: u32,
    measured_memory_mb: u32,
    settings: &PlannerSettings,
) -> (Fit, Option<Rotation>) {
    let Some(slots) = slots_per_student(measured_memory_mb, settings) else {
        return (Fit::TooMuchMemory, None);
    };
    let seats = seats(settings.lab_shares(), slots);
    let plan = rotation(students, lab_minutes, seats, settings.changeover_minutes);
    if plan.is_none() {
        return (Fit::OverThreshold, None);
    }
    let needed = gpu_minutes_needed(students, gpu_experiment_minutes, settings);
    let offered = gpu_minutes_offered(seats, lab_minutes);
    (
        fits(needed, offered, settings.approval_threshold_percent),
        plan,
    )
}
