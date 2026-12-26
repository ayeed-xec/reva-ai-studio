use std::num::NonZeroU32;

use serde::Serialize;
use studio_compute::workload::WorkloadPhase;
use time::{Duration, OffsetDateTime, Time, UtcOffset, Weekday};

const DAY_STARTS_HOUR: u8 = 8;
const NIGHT_STARTS_HOUR: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "queue_job_state", rename_all = "snake_case")]
pub(crate) enum JobState {
    Waiting,
    Running,
    Succeeded,
    Failed,
    Stopped,
}

impl JobState {
    pub(crate) fn is_live(self) -> bool {
        matches!(self, Self::Waiting | Self::Running)
    }

    pub(crate) fn may_resume(self) -> bool {
        matches!(self, Self::Failed | Self::Stopped)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "queue_window_state", rename_all = "snake_case")]
pub(crate) enum WindowState {
    Requested,
    Approved,
    Declined,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) state: JobState,
    pub(crate) outcome: Option<String>,
}

pub(crate) struct ApprovedWindow {
    pub(crate) starts_at: OffsetDateTime,
    pub(crate) ends_at: OffsetDateTime,
    pub(crate) gpu_shares: i32,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Refusal {
    #[error(
        "This needs more than one GPU share. Ask for a night or weekend whole-GPU window, or reduce the batch size."
    )]
    NeedsWholeGpuWindow,
    #[error(
        "Your whole-GPU window allows {allowed} GPU shares. Reduce the GPU shares to {allowed} or ask for a larger window."
    )]
    WindowTooSmall { allowed: i32 },
    #[error(
        "Your whole-GPU window ends at {ends}. Shorten the time limit so the job ends by then, or ask for a longer window."
    )]
    WindowEndsSooner { ends: String },
    #[error(
        "Whole-GPU windows run at night (20:00 to 08:00) or at the weekend. Choose a start time in those hours."
    )]
    NotOffHours,
    #[error("This window runs into weekday working hours. End it by {latest}.")]
    RunsIntoWorkingHours { latest: String },
    #[error("A whole-GPU window is for 2 to {max} GPU shares; one share needs no window.")]
    WindowShares { max: u32 },
    #[error("The window must end after it starts, and after now.")]
    WindowTimes,
    #[error(
        "Another of your jobs is already using the checkpoint folder {folder}. Wait for it to finish or choose another folder."
    )]
    FolderBusy { folder: String },
    #[error(
        "This job needs {needed} minutes of GPU time ({shares} GPU shares for {hours} hours) and you have {left} left. Ask for GPU time first, or lower the shares or the time limit."
    )]
    NeedsGpuTime {
        needed: u32,
        left: u32,
        shares: u32,
        hours: u32,
    },
}

pub(crate) fn require_gpu_time(
    shares: NonZeroU32,
    hours: NonZeroU32,
    left: u32,
) -> Result<(), Refusal> {
    let needed = shares.get().saturating_mul(hours.get()).saturating_mul(60);
    if left >= needed {
        Ok(())
    } else {
        Err(Refusal::NeedsGpuTime {
            needed,
            left,
            shares: shares.get(),
            hours: hours.get(),
        })
    }
}

pub(crate) fn admit(
    shares: NonZeroU32,
    limit: Duration,
    windows: &[ApprovedWindow],
    now: OffsetDateTime,
    offset: UtcOffset,
) -> Result<(), Refusal> {
    if shares == NonZeroU32::MIN {
        return Ok(());
    }
    let active: Vec<&ApprovedWindow> = windows
        .iter()
        .filter(|window| window.starts_at <= now && now < window.ends_at)
        .collect();
    let large_enough: Vec<&&ApprovedWindow> = active
        .iter()
        .filter(|window| i64::from(window.gpu_shares) >= i64::from(shares.get()))
        .collect();
    if large_enough.iter().any(|window| {
        now.checked_add(limit)
            .is_some_and(|end| end <= window.ends_at)
    }) {
        return Ok(());
    }
    if let Some(window) = large_enough.iter().max_by_key(|window| window.ends_at) {
        return Err(Refusal::WindowEndsSooner {
            ends: clock_time(window.ends_at, offset),
        });
    }
    match active.iter().map(|window| window.gpu_shares).max() {
        Some(allowed) => Err(Refusal::WindowTooSmall { allowed }),
        None => Err(Refusal::NeedsWholeGpuWindow),
    }
}

pub(crate) fn check_window(
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
    shares: u32,
    pool_shares: NonZeroU32,
    now: OffsetDateTime,
    offset: UtcOffset,
) -> Result<(), Refusal> {
    if shares < 2 || shares > pool_shares.get() {
        return Err(Refusal::WindowShares {
            max: pool_shares.get(),
        });
    }
    if ends_at <= starts_at || ends_at <= now {
        return Err(Refusal::WindowTimes);
    }
    let latest = off_hours_end(starts_at, offset).ok_or(Refusal::NotOffHours)?;
    if ends_at > latest {
        return Err(Refusal::RunsIntoWorkingHours {
            latest: format!(
                "{} {}",
                latest.to_offset(offset).weekday(),
                clock_time(latest, offset)
            ),
        });
    }
    Ok(())
}

pub(crate) fn off_hours_end(at: OffsetDateTime, offset: UtcOffset) -> Option<OffsetDateTime> {
    let local = at.to_offset(offset);
    let weekday = !is_weekend(local.weekday());
    if weekday && (DAY_STARTS_HOUR..NIGHT_STARTS_HOUR).contains(&local.hour()) {
        return None;
    }
    let morning = local.replace_time(Time::from_hms(DAY_STARTS_HOUR, 0, 0).ok()?);
    let mut end = if local < morning {
        morning
    } else {
        morning.checked_add(Duration::DAY)?
    };
    while is_weekend(end.weekday()) {
        end = end.checked_add(Duration::DAY)?;
    }
    Some(end)
}

pub(crate) fn observe(state: JobState, phase: Option<&WorkloadPhase>) -> Option<Change> {
    if !state.is_live() {
        return None;
    }
    let change = match phase {
        None => Change {
            state: JobState::Stopped,
            outcome: Some(
                "The job is no longer on the cluster. Resume it to continue from its last checkpoint."
                    .to_owned(),
            ),
        },
        Some(WorkloadPhase::Terminating) => return None,
        Some(WorkloadPhase::Pending) => Change {
            state: JobState::Waiting,
            outcome: None,
        },
        Some(WorkloadPhase::Running) => Change {
            state: JobState::Running,
            outcome: None,
        },
        Some(WorkloadPhase::Succeeded) => Change {
            state: JobState::Succeeded,
            outcome: Some("Finished.".to_owned()),
        },
        Some(WorkloadPhase::Failed(reason)) => Change {
            state: JobState::Failed,
            outcome: Some(format!(
                "The job stopped with an error or reached its time limit ({reason}). Resume it to continue from its last checkpoint."
            )),
        },
    };
    (change.state != state).then_some(change)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PoolUse {
    pub(crate) free: u32,
    pub(crate) booked: u32,
}

pub(crate) fn why_waiting(
    ahead: i64,
    needs: i32,
    pool: Option<PoolUse>,
    paused: bool,
    sent: bool,
) -> String {
    let mut reasons = Vec::with_capacity(4);
    if paused {
        reasons.push("It was paused to make room for a booked GPU session and is back in the queue. It continues from its last checkpoint.".to_owned());
    } else if sent {
        return "A GPU share is free, so it should start within a few minutes.".to_owned();
    }
    match ahead {
        0 => {}
        1 => reasons.push("1 experiment is ahead of it.".to_owned()),
        many => reasons.push(format!("{many} experiments are ahead of it.")),
    }
    match pool {
        None => reasons.push(
            "The cluster did not answer, so free GPU shares could not be counted.".to_owned(),
        ),
        Some(PoolUse { free, booked }) if i64::from(free) < i64::from(needs) => {
            reasons.push(if free == 0 {
                "All GPU shares are busy with other experiments, fine-tune sessions or research models.".to_owned()
            } else {
                format!("It needs {needs} GPU shares and only {free} is free right now.")
            });
            match booked {
                0 => {}
                1 => reasons.push(
                    "1 GPU share is held for a booked GPU session that is due now.".to_owned(),
                ),
                many => reasons.push(format!(
                    "{many} GPU shares are held for booked GPU sessions that are due now."
                )),
            }
        }
        Some(_) if ahead == 0 && !paused => reasons.push(
            "A GPU share is free now. The job starts once its time limit ends before the next booked GPU session on that share, and the cluster takes it; it is offered again every minute.".to_owned(),
        ),
        Some(_) => {}
    }
    reasons.join(" ")
}

fn is_weekend(day: Weekday) -> bool {
    matches!(day, Weekday::Saturday | Weekday::Sunday)
}

fn clock_time(at: OffsetDateTime, offset: UtcOffset) -> String {
    let local = at.to_offset(offset);
    format!("{:02}:{:02}", local.hour(), local.minute())
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use studio_compute::workload::WorkloadPhase;
    use time::{Duration, OffsetDateTime, UtcOffset};

    use super::{
        ApprovedWindow, JobState, PoolUse, Refusal, admit, check_window, observe, off_hours_end,
        why_waiting,
    };

    const MONDAY_NINE_PM_IST: i64 = 1_796_052_600;

    fn ist() -> UtcOffset {
        UtcOffset::from_hms(5, 30, 0).unwrap_or(UtcOffset::UTC)
    }

    fn monday_night() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_PM_IST)
            .unwrap_or(OffsetDateTime::UNIX_EPOCH)
    }

    fn shares(count: u32) -> NonZeroU32 {
        NonZeroU32::new(count).unwrap_or(NonZeroU32::MIN)
    }

    #[test]
    fn the_fixture_is_monday_nine_pm_in_india() {
        let local = monday_night().to_offset(ist());

        assert_eq!(local.weekday(), time::Weekday::Monday);
        assert_eq!(local.hour(), 21);
    }

    #[test]
    fn one_share_needs_no_window() {
        assert_eq!(
            admit(shares(1), Duration::hours(8), &[], monday_night(), ist()),
            Ok(())
        );
    }

    #[test]
    fn refuses_more_than_one_share_without_a_window_and_names_the_alternatives() {
        let refusal = admit(shares(2), Duration::hours(8), &[], monday_night(), ist());

        assert_eq!(refusal, Err(Refusal::NeedsWholeGpuWindow));
        assert_eq!(
            Refusal::NeedsWholeGpuWindow.to_string(),
            "This needs more than one GPU share. Ask for a night or weekend whole-GPU window, or reduce the batch size."
        );
    }

    #[test]
    fn an_active_approved_window_admits_a_job_that_ends_inside_it() {
        let now = monday_night();
        let window = ApprovedWindow {
            starts_at: now - Duration::hours(1),
            ends_at: now + Duration::hours(11),
            gpu_shares: 4,
        };

        assert_eq!(
            admit(shares(4), Duration::hours(10), &[window], now, ist()),
            Ok(())
        );
    }

    #[test]
    fn a_window_that_ends_before_the_time_limit_names_its_end() {
        let now = monday_night();
        let window = ApprovedWindow {
            starts_at: now,
            ends_at: now + Duration::hours(11),
            gpu_shares: 2,
        };

        assert_eq!(
            admit(shares(2), Duration::hours(12), &[window], now, ist()),
            Err(Refusal::WindowEndsSooner {
                ends: "08:00".to_owned()
            })
        );
    }

    #[test]
    fn a_window_for_fewer_shares_says_how_many_it_allows() {
        let now = monday_night();
        let window = ApprovedWindow {
            starts_at: now,
            ends_at: now + Duration::hours(11),
            gpu_shares: 2,
        };

        assert_eq!(
            admit(shares(3), Duration::hours(1), &[window], now, ist()),
            Err(Refusal::WindowTooSmall { allowed: 2 })
        );
    }

    #[test]
    fn a_window_that_has_not_started_does_not_count() {
        let now = monday_night();
        let window = ApprovedWindow {
            starts_at: now + Duration::hours(1),
            ends_at: now + Duration::hours(10),
            gpu_shares: 4,
        };

        assert_eq!(
            admit(shares(2), Duration::hours(1), &[window], now, ist()),
            Err(Refusal::NeedsWholeGpuWindow)
        );
    }

    #[test]
    fn weekday_nights_end_at_eight_the_next_morning() {
        let end = off_hours_end(monday_night(), ist()).map(|end| end.to_offset(ist()));

        assert_eq!(
            end.map(|end| (end.weekday(), end.hour())),
            Some((time::Weekday::Tuesday, 8))
        );
    }

    #[test]
    fn friday_night_runs_through_the_weekend_to_monday_morning() {
        let friday_night = monday_night() + Duration::days(4);
        let saturday_noon = friday_night + Duration::hours(15);

        for start in [friday_night, saturday_noon] {
            let end = off_hours_end(start, ist()).map(|end| end.to_offset(ist()));
            assert_eq!(
                end.map(|end| (end.weekday(), end.hour())),
                Some((time::Weekday::Monday, 8))
            );
        }
    }

    #[test]
    fn weekday_working_hours_are_not_off_hours() {
        let tuesday_noon = monday_night() + Duration::hours(15);

        assert_eq!(off_hours_end(tuesday_noon, ist()), None);
        assert_eq!(
            check_window(
                tuesday_noon,
                tuesday_noon + Duration::hours(2),
                2,
                shares(4),
                monday_night(),
                ist()
            ),
            Err(Refusal::NotOffHours)
        );
    }

    #[test]
    fn a_window_may_not_run_into_the_working_day() {
        let start = monday_night();

        assert_eq!(
            check_window(
                start,
                start + Duration::hours(12),
                2,
                shares(4),
                start,
                ist()
            ),
            Err(Refusal::RunsIntoWorkingHours {
                latest: "Tuesday 08:00".to_owned()
            })
        );
        assert_eq!(
            check_window(
                start,
                start + Duration::hours(11),
                2,
                shares(4),
                start,
                ist()
            ),
            Ok(())
        );
    }

    #[test]
    fn a_window_is_for_two_shares_up_to_the_pool() {
        let start = monday_night();
        let end = start + Duration::hours(2);

        for count in [0, 1, 5] {
            assert_eq!(
                check_window(start, end, count, shares(4), start, ist()),
                Err(Refusal::WindowShares { max: 4 })
            );
        }
    }

    #[test]
    fn the_cluster_phase_moves_a_live_job() {
        assert_eq!(
            observe(JobState::Waiting, Some(&WorkloadPhase::Pending)),
            None
        );
        assert_eq!(
            observe(JobState::Waiting, Some(&WorkloadPhase::Running)).map(|change| change.state),
            Some(JobState::Running)
        );
        assert_eq!(
            observe(JobState::Running, Some(&WorkloadPhase::Pending)).map(|change| change.state),
            Some(JobState::Waiting)
        );
        assert_eq!(
            observe(JobState::Running, None).map(|change| change.state),
            Some(JobState::Stopped)
        );
        assert_eq!(
            observe(
                JobState::Running,
                Some(&WorkloadPhase::Failed("exit 124".to_owned()))
            )
            .map(|change| change.state),
            Some(JobState::Failed)
        );
        assert_eq!(
            observe(JobState::Stopped, Some(&WorkloadPhase::Running)),
            None
        );
    }

    #[test]
    fn explains_waiting_in_plain_words() {
        let pool = |free, booked| Some(PoolUse { free, booked });

        assert_eq!(
            why_waiting(2, 1, pool(0, 0), false, false),
            "2 experiments are ahead of it. All GPU shares are busy with other experiments, fine-tune sessions or research models."
        );
        assert_eq!(
            why_waiting(0, 2, pool(1, 0), false, false),
            "It needs 2 GPU shares and only 1 is free right now."
        );
        assert_eq!(
            why_waiting(0, 1, pool(0, 2), false, false),
            "All GPU shares are busy with other experiments, fine-tune sessions or research models. 2 GPU shares are held for booked GPU sessions that are due now."
        );
        assert_eq!(
            why_waiting(0, 1, pool(1, 0), false, true),
            "A GPU share is free, so it should start within a few minutes."
        );
        assert!(why_waiting(1, 1, None, true, true).starts_with("It was paused to make room"));
    }
}
