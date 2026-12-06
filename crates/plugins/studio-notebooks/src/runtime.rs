use serde::{Deserialize, Serialize};
use studio_plugin::PolicyField;
use time::{OffsetDateTime, Time, UtcOffset};

use crate::shelf::{ClassGpu, RunsOn};

mod store;

pub(crate) use store::{minutes_used_today, started, stopped};

pub const STUDENT_GPU_MINUTES: PolicyField = PolicyField::number(
    "notebooks.student_gpu_minutes",
    "GPU minutes a day for each student",
    "How long each person may run lab notebooks on a class GPU share each day. It resets at midnight India time and does not roll over.",
    (0, 600),
    30,
    "minutes",
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Browser,
    Gpu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LabAllows {
    Browser,
    Gpu,
    Either,
}

impl LabAllows {
    pub(crate) fn of(runs_on: RunsOn) -> Self {
        match runs_on {
            RunsOn::Browser => Self::Browser,
            RunsOn::Server { .. } => Self::Gpu,
            RunsOn::Either { .. } => Self::Either,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Facts {
    pub(crate) hub: bool,
    pub(crate) own_lab: bool,
    pub(crate) minutes_left: u32,
    pub(crate) minutes_per_day: u32,
    pub(crate) gpu: ClassGpu,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuntimeOffer {
    lab_allows: LabAllows,
    gpu_open: bool,
    gpu_closed_because: Option<String>,
    minutes_left: u32,
    minutes_per_day: u32,
    sizes_gb: Vec<u16>,
}

impl RuntimeOffer {
    pub(crate) fn new(lab_allows: LabAllows, facts: Facts) -> Self {
        let closed = gpu_refusal(lab_allows, &facts);
        Self {
            lab_allows,
            gpu_open: closed.is_none(),
            gpu_closed_because: closed,
            minutes_left: facts.minutes_left,
            minutes_per_day: facts.minutes_per_day,
            sizes_gb: facts.gpu.sizes_gb,
        }
    }

    pub(crate) fn refusal(&self) -> Option<&str> {
        self.gpu_closed_because.as_deref()
    }
}

pub(crate) fn gpu_refusal(lab_allows: LabAllows, facts: &Facts) -> Option<String> {
    if lab_allows == LabAllows::Browser {
        return Some("Your faculty set this lab to run in your browser.".to_owned());
    }
    if !facts.hub {
        return Some("GPU notebooks aren't set up yet.".to_owned());
    }
    if lab_allows == LabAllows::Gpu {
        return None;
    }
    if !facts.own_lab {
        return Some(
            "A GPU is only for the lab notebooks your faculty assigned to you.".to_owned(),
        );
    }
    if facts.minutes_per_day == 0 {
        return Some("GPU time for lab notebooks is turned off.".to_owned());
    }
    if facts.minutes_left == 0 {
        return Some(format!(
            "You have used today's {} GPU minutes. They come back at midnight.",
            facts.minutes_per_day
        ));
    }
    if !facts.gpu.free {
        return Some(
            "Every class GPU share is busy right now. Try again in a few minutes.".to_owned(),
        );
    }
    None
}

fn india() -> UtcOffset {
    UtcOffset::from_hms(5, 30, 0).unwrap_or(UtcOffset::UTC)
}

pub(crate) fn day_start(now: OffsetDateTime) -> OffsetDateTime {
    now.to_offset(india()).replace_time(Time::MIDNIGHT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            hub: true,
            own_lab: true,
            minutes_left: 30,
            minutes_per_day: 30,
            gpu: ClassGpu {
                sizes_gb: vec![48],
                free: true,
            },
        }
    }

    #[test]
    fn a_student_may_choose_a_gpu_for_their_own_lab_when_a_share_is_free() {
        assert_eq!(gpu_refusal(LabAllows::Either, &facts()), None);
    }

    #[test]
    fn the_lab_setting_wins_over_the_student() {
        assert!(gpu_refusal(LabAllows::Browser, &facts()).is_some());
        let elsewhere = Facts {
            own_lab: false,
            ..facts()
        };
        assert_eq!(gpu_refusal(LabAllows::Gpu, &elsewhere), None);
        assert!(gpu_refusal(LabAllows::Either, &elsewhere).is_some());
    }

    #[test]
    fn no_hub_closes_the_gpu_with_a_plain_reason() {
        let none = Facts {
            hub: false,
            ..facts()
        };
        assert_eq!(
            gpu_refusal(LabAllows::Either, &none).as_deref(),
            Some("GPU notebooks aren't set up yet.")
        );
    }

    #[test]
    fn a_used_allowance_or_a_busy_cluster_closes_the_gpu() {
        let used = Facts {
            minutes_left: 0,
            ..facts()
        };
        let busy = Facts {
            gpu: ClassGpu {
                sizes_gb: vec![48],
                free: false,
            },
            ..facts()
        };
        assert!(
            gpu_refusal(LabAllows::Either, &used)
                .is_some_and(|reason| reason.contains("today's 30 GPU minutes"))
        );
        assert!(gpu_refusal(LabAllows::Either, &busy).is_some());
    }

    #[test]
    fn the_day_starts_at_midnight_in_india() -> Result<(), time::error::ComponentRange> {
        let evening = OffsetDateTime::from_unix_timestamp(1_796_659_200)?;
        let start = day_start(evening);
        assert_eq!(start.offset(), india());
        assert_eq!(start.time(), Time::MIDNIGHT);
        assert!(start <= evening);
        assert!(evening - start < time::Duration::DAY);
        Ok(())
    }
}
