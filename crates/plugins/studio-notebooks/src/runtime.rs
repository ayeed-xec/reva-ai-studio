use serde::{Deserialize, Serialize};
use studio_plugin::PolicyField;
use time::{OffsetDateTime, Time, UtcOffset};

use crate::shelf::{ClassGpu, RunsOn};
use std::num::NonZeroU32;

mod store;

pub(crate) use store::{minutes_used_today, open_sessions, started, stopped};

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
    CpuServer,
    Gpu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LabAllows {
    Browser,
    Server,
    Either,
}

impl LabAllows {
    pub(crate) fn of(runs_on: RunsOn) -> Self {
        match runs_on {
            RunsOn::Browser => Self::Browser,
            RunsOn::Server { .. } => Self::Server,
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
    pub(crate) memory_mib: Option<NonZeroU32>,
    pub(crate) gpu: ClassGpu,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Machine {
    kind: Choice,
    name: String,
    detail: String,
    gpu_gb: Option<u16>,
    free: Option<bool>,
    open: bool,
    closed_because: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuntimeOffer {
    lab_allows: LabAllows,
    machines: Vec<Machine>,
    minutes_left: u32,
    minutes_per_day: u32,
}

impl RuntimeOffer {
    pub(crate) fn new(lab_allows: LabAllows, facts: &Facts) -> Self {
        Self {
            lab_allows,
            machines: machines(lab_allows, facts),
            minutes_left: facts.minutes_left,
            minutes_per_day: facts.minutes_per_day,
        }
    }

    pub(crate) fn pick(&self, kind: Choice, gpu_gb: Option<u16>) -> Result<Option<u16>, String> {
        let wanted: Vec<&Machine> = self
            .machines
            .iter()
            .filter(|machine| {
                machine.kind == kind && (gpu_gb.is_none() || machine.gpu_gb == gpu_gb)
            })
            .collect();
        match wanted.iter().find(|machine| machine.open) {
            Some(machine) => Ok(machine.gpu_gb),
            None => Err(wanted
                .first()
                .and_then(|machine| machine.closed_because.clone())
                .unwrap_or_else(|| "That machine is not offered for this lab.".to_owned())),
        }
    }
}

const BROWSER_ONLY: &str = "Your faculty set this lab to run in your browser.";
const SERVER_ONLY: &str = "Your faculty set this lab to run on a CPU server.";
const NO_HUB: &str = "GPU and server notebooks aren't set up yet.";
const NOT_YOURS: &str = "Machines are only for the lab notebooks your faculty assigned to you.";

fn gigabytes(memory_mib: NonZeroU32) -> String {
    let tenths = (memory_mib.get() * 10 + 512) / 1024;
    if tenths.is_multiple_of(10) {
        format!("{}", tenths / 10)
    } else {
        format!("{}.{}", tenths / 10, tenths % 10)
    }
}

pub(crate) fn machines(lab_allows: LabAllows, facts: &Facts) -> Vec<Machine> {
    let server_closed = match lab_allows {
        LabAllows::Browser => Some(BROWSER_ONLY),
        _ if !facts.hub => Some(NO_HUB),
        LabAllows::Either if !facts.own_lab => Some(NOT_YOURS),
        _ => None,
    };
    let gpu_closed = match lab_allows {
        LabAllows::Server => Some(SERVER_ONLY.to_owned()),
        _ => server_closed.map(str::to_owned),
    }
    .or_else(|| {
        if facts.minutes_per_day == 0 {
            Some("GPU time for lab notebooks is turned off.".to_owned())
        } else if facts.minutes_left == 0 {
            Some(format!(
                "You have used today's {} GPU minutes. They come back at midnight.",
                facts.minutes_per_day
            ))
        } else {
            None
        }
    });
    let mut list = vec![
        Machine {
            kind: Choice::Browser,
            name: "CPU (runs in your browser)".to_owned(),
            detail: "Nothing to install. Good for pandas and scikit-learn; no PyTorch.".to_owned(),
            gpu_gb: None,
            free: None,
            open: lab_allows != LabAllows::Server,
            closed_because: (lab_allows == LabAllows::Server).then(|| SERVER_ONLY.to_owned()),
        },
        Machine {
            kind: Choice::CpuServer,
            name: "CPU server".to_owned(),
            detail: facts.memory_mib.map_or_else(
                || "Runs on a REVA server.".to_owned(),
                |memory| format!("{} GB memory on a REVA server.", gigabytes(memory)),
            ),
            gpu_gb: None,
            free: None,
            open: server_closed.is_none(),
            closed_because: server_closed.map(str::to_owned),
        },
    ];
    if facts.gpu.shares.is_empty() {
        list.push(Machine {
            kind: Choice::Gpu,
            name: "GPU".to_owned(),
            detail: "A class GPU share.".to_owned(),
            gpu_gb: None,
            free: None,
            open: false,
            closed_because: Some(
                gpu_closed
                    .clone()
                    .unwrap_or_else(|| "No class GPU shares are set up yet.".to_owned()),
            ),
        });
    }
    for share in &facts.gpu.shares {
        let closed = gpu_closed.clone().or_else(|| {
            (!share.free).then(|| {
                "Every share of this size is busy right now. Try again in a few minutes.".to_owned()
            })
        });
        list.push(Machine {
            kind: Choice::Gpu,
            name: format!("GPU {}", share.name),
            detail: format!("{} GB GPU memory, a class share.", share.size_gb),
            gpu_gb: Some(share.size_gb),
            free: Some(share.free),
            open: closed.is_none(),
            closed_because: closed,
        });
    }
    list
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
    use crate::shelf::GpuShare;

    fn facts() -> Facts {
        Facts {
            hub: true,
            own_lab: true,
            minutes_left: 30,
            minutes_per_day: 30,
            memory_mib: NonZeroU32::new(4096),
            gpu: ClassGpu {
                shares: vec![
                    GpuShare {
                        name: "mig-3g.48gb".to_owned(),
                        size_gb: 48,
                        free: true,
                    },
                    GpuShare {
                        name: "a100-80gb".to_owned(),
                        size_gb: 80,
                        free: false,
                    },
                ],
            },
        }
    }

    fn reasons(lab_allows: LabAllows, facts: &Facts) -> Vec<(Choice, Option<String>)> {
        machines(lab_allows, facts)
            .into_iter()
            .map(|machine| (machine.kind, machine.closed_because))
            .collect()
    }

    #[test]
    fn a_student_sees_every_machine_with_sizes_and_which_shares_are_free() {
        let list = machines(LabAllows::Either, &facts());
        let names: Vec<(&str, &str, bool)> = list
            .iter()
            .map(|machine| (machine.name.as_str(), machine.detail.as_str(), machine.open))
            .collect();
        assert_eq!(
            names,
            [
                (
                    "CPU (runs in your browser)",
                    "Nothing to install. Good for pandas and scikit-learn; no PyTorch.",
                    true
                ),
                ("CPU server", "4 GB memory on a REVA server.", true),
                ("GPU mig-3g.48gb", "48 GB GPU memory, a class share.", true),
                ("GPU a100-80gb", "80 GB GPU memory, a class share.", false),
            ]
        );
        assert_eq!(list[3].free, Some(false));
    }

    #[test]
    fn the_lab_setting_wins_over_the_student() {
        let browser = reasons(LabAllows::Browser, &facts());
        assert_eq!(browser[0].1, None);
        assert!(
            browser[1..]
                .iter()
                .all(|(_, reason)| reason.as_deref() == Some(BROWSER_ONLY))
        );
        let server = reasons(LabAllows::Server, &facts());
        assert_eq!(server[0].1.as_deref(), Some(SERVER_ONLY));
        assert_eq!(server[1].1, None);
        assert_eq!(server[2].1.as_deref(), Some(SERVER_ONLY));
        let elsewhere = Facts {
            own_lab: false,
            ..facts()
        };
        assert_eq!(reasons(LabAllows::Server, &elsewhere)[1].1, None);
        assert_eq!(
            reasons(LabAllows::Either, &elsewhere)[1].1.as_deref(),
            Some(NOT_YOURS)
        );
    }

    #[test]
    fn no_hub_closes_every_server_machine_with_a_plain_reason() {
        let none = Facts {
            hub: false,
            ..facts()
        };
        let list = reasons(LabAllows::Either, &none);
        assert_eq!(list[0].1, None);
        assert!(
            list[1..]
                .iter()
                .all(|(_, reason)| reason.as_deref() == Some(NO_HUB))
        );
    }

    #[test]
    fn used_minutes_close_the_gpus_but_not_the_cpu_server() {
        let used = Facts {
            minutes_left: 0,
            ..facts()
        };
        let list = reasons(LabAllows::Either, &used);
        assert_eq!(list[1].1, None);
        assert!(
            list[2]
                .1
                .as_deref()
                .is_some_and(|reason| reason.contains("today's 30 GPU minutes"))
        );
        let off = Facts {
            minutes_per_day: 0,
            ..facts()
        };
        assert_eq!(
            reasons(LabAllows::Either, &off)[2].1.as_deref(),
            Some("GPU time for lab notebooks is turned off.")
        );
    }

    #[test]
    fn no_shares_still_shows_a_closed_gpu_with_its_reason() {
        let bare = Facts {
            gpu: ClassGpu::default(),
            ..facts()
        };
        let list = machines(LabAllows::Either, &bare);
        assert_eq!(list.len(), 3);
        assert_eq!(
            list[2].closed_because.as_deref(),
            Some("No class GPU shares are set up yet.")
        );
    }

    #[test]
    fn picking_a_busy_share_gives_its_reason_and_a_free_one_its_size() {
        let offer = RuntimeOffer::new(LabAllows::Either, &facts());
        assert_eq!(offer.pick(Choice::Gpu, None), Ok(Some(48)));
        assert_eq!(offer.pick(Choice::Gpu, Some(48)), Ok(Some(48)));
        assert!(
            offer
                .pick(Choice::Gpu, Some(80))
                .is_err_and(|reason| reason.contains("busy"))
        );
        assert_eq!(offer.pick(Choice::CpuServer, None), Ok(None));
        assert!(offer.pick(Choice::Gpu, Some(12)).is_err());
    }

    #[test]
    fn memory_reads_in_gigabytes() {
        assert_eq!(gigabytes(NonZeroU32::MIN.saturating_add(1023)), "1");
        assert_eq!(gigabytes(NonZeroU32::MIN.saturating_add(1535)), "1.5");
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
