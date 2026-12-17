pub mod store;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::contract::TurnState;
use crate::directory::Activity;

pub const STUCK_MINUTES: i64 = 10;
pub const REPEATED_ERRORS: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StuckRule {
    pub idle_minutes: u32,
    pub failed_runs: u32,
    pub failure_window_minutes: u32,
}

impl Default for StuckRule {
    fn default() -> Self {
        Self {
            idle_minutes: u32::try_from(STUCK_MINUTES).unwrap_or(10),
            failed_runs: REPEATED_ERRORS,
            failure_window_minutes: u32::try_from(STUCK_MINUTES).unwrap_or(10),
        }
    }
}

impl StuckRule {
    pub fn of(settings: &crate::settings::PlannerSettings) -> Self {
        Self {
            idle_minutes: settings.stuck_idle_minutes.max(1),
            failed_runs: settings.stuck_failed_runs.max(1),
            failure_window_minutes: settings.stuck_failure_window_minutes.max(1),
        }
    }
}
pub const MAX_EXTRA_MINUTES: u32 = 120;
pub const MAX_MESSAGE_CHARS: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveStatus {
    NotJoined,
    OnCpu,
    OnGpu,
    Waiting,
    Stuck,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuNow {
    pub joined_at: Option<OffsetDateTime>,
    pub last_seen_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StudentFacts {
    pub lab_joined_at: Option<OffsetDateTime>,
    pub lab_last_seen_at: Option<OffsetDateTime>,
    pub gpu_now: Option<GpuNow>,
    pub waiting: bool,
    pub activity: Option<Activity>,
}

impl StudentFacts {
    pub fn last_active_at(&self) -> Option<OffsetDateTime> {
        [
            self.lab_last_seen_at,
            self.gpu_now.and_then(|gpu| gpu.last_seen_at),
            self.activity.and_then(|activity| activity.last_saved_at),
            self.activity.and_then(|activity| activity.last_check_at),
        ]
        .into_iter()
        .flatten()
        .max()
    }

    pub fn joined(&self) -> bool {
        self.lab_joined_at.is_some()
            || self.gpu_now.is_some_and(|gpu| gpu.joined_at.is_some())
            || self.last_active_at().is_some()
            || self.activity.is_some_and(|activity| activity.submitted)
    }

    pub fn worked(&self) -> bool {
        self.activity.is_some_and(|activity| {
            activity.last_saved_at.is_some() || activity.checks_run > 0 || activity.submitted
        })
    }

    pub fn joined_lab(&self) -> bool {
        self.joined()
            || self
                .activity
                .is_some_and(|activity| activity.gpu_minutes > 0)
    }

    pub fn submitted(&self) -> bool {
        self.activity.is_some_and(|activity| activity.submitted)
    }
}

pub fn status(facts: &StudentFacts, now: OffsetDateTime, rule: StuckRule) -> LiveStatus {
    if facts.submitted() {
        return LiveStatus::Finished;
    }
    if !facts.joined() {
        return if facts.waiting {
            LiveStatus::Waiting
        } else {
            LiveStatus::NotJoined
        };
    }
    let errors = facts
        .activity
        .map_or(0, |activity| activity.failed_recently);
    let idle = facts
        .last_active_at()
        .is_none_or(|seen| now - seen > Duration::minutes(i64::from(rule.idle_minutes)));
    if errors >= rule.failed_runs || idle {
        return LiveStatus::Stuck;
    }
    if facts.gpu_now.is_some_and(|gpu| gpu.joined_at.is_some()) {
        return LiveStatus::OnGpu;
    }
    if facts.waiting {
        return LiveStatus::Waiting;
    }
    LiveStatus::OnCpu
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoAttendance {
    pub present: bool,
    pub completed: bool,
    pub cpu_minutes: u32,
    pub gpu_minutes: u32,
    pub checks_run: u32,
    pub submitted: bool,
}

pub fn auto_attendance(facts: &StudentFacts, seen_seconds: u32) -> AutoAttendance {
    let gpu_minutes = facts.activity.map_or(0, |activity| activity.gpu_minutes);
    let seen_minutes = seen_seconds / 60;
    AutoAttendance {
        present: facts.joined_lab() && facts.worked(),
        completed: facts.submitted(),
        cpu_minutes: seen_minutes.saturating_sub(gpu_minutes),
        gpu_minutes,
        checks_run: facts.activity.map_or(0, |activity| activity.checks_run),
        submitted: facts.submitted(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seat {
    pub share: usize,
    pub slot: i16,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
}

pub fn overlaps(seat: &Seat, from: OffsetDateTime, to: OffsetDateTime) -> bool {
    seat.starts_at < to && from < seat.ends_at
}

pub fn free_slots(
    taken: &[Seat],
    share: usize,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Vec<i16> {
    (0..4)
        .filter(|slot| {
            !taken
                .iter()
                .any(|seat| seat.share == share && seat.slot == *slot && overlaps(seat, from, to))
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveTurnView {
    pub id: Uuid,
    pub state: TurnState,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveStudent {
    pub user_id: Uuid,
    pub name: String,
    pub roll_number: Option<String>,
    pub status: LiveStatus,
    pub waiting: bool,
    pub turn: Option<LiveTurnView>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_active_at: Option<OffsetDateTime>,
    pub checks_run: u32,
    pub failed_recently: u32,
    pub submitted: bool,
    pub gpu_minutes: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCounts {
    pub not_joined: u32,
    pub on_cpu: u32,
    pub on_gpu: u32,
    pub waiting: u32,
    pub stuck: u32,
    pub finished: u32,
}

impl LiveCounts {
    pub fn of(students: &[LiveStudent]) -> Self {
        let mut counts = Self::default();
        for student in students {
            let count = match student.status {
                LiveStatus::NotJoined => &mut counts.not_joined,
                LiveStatus::OnCpu => &mut counts.on_cpu,
                LiveStatus::OnGpu => &mut counts.on_gpu,
                LiveStatus::Waiting => &mut counts.waiting,
                LiveStatus::Stuck => &mut counts.stuck,
                LiveStatus::Finished => &mut counts.finished,
            };
            *count = count.saturating_add(1);
        }
        counts
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveMessage {
    pub id: Uuid,
    pub reservation_id: Uuid,
    pub student_id: Uuid,
    pub sender_id: Uuid,
    pub title: String,
    pub body: String,
    #[serde(with = "time::serde::rfc3339")]
    pub sent_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveClass {
    pub reservation_id: Uuid,
    pub title: String,
    pub lab_id: Option<Uuid>,
    pub cohort_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
    pub running: bool,
    pub stuck_minutes: u32,
    pub counts: LiveCounts,
    pub students: Vec<LiveStudent>,
    pub messages: Vec<LiveMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassSummary {
    pub reservation_id: Uuid,
    pub title: String,
    pub cohort_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
    pub running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRequest {
    pub student_id: Uuid,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwapRequest {
    pub first_student_id: Uuid,
    pub second_student_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinutesRequest {
    pub student_id: Uuid,
    pub minutes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttendanceStatus {
    Completed,
    Present,
    Joined,
    Absent,
}

impl AttendanceStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Completed => "Completed",
            Self::Present => "Present",
            Self::Joined => "Joined only",
            Self::Absent => "Absent",
        }
    }

    pub fn of(joined: bool, present: bool, completed: bool) -> Self {
        match studio_ports::class_records::Mark::of(joined, present, completed) {
            studio_ports::class_records::Mark::Completed => Self::Completed,
            studio_ports::class_records::Mark::Present => Self::Present,
            studio_ports::class_records::Mark::Joined => Self::Joined,
            studio_ports::class_records::Mark::Absent => Self::Absent,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceMarks {
    pub present: bool,
    pub completed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceRow {
    pub user_id: Uuid,
    pub name: String,
    pub roll_number: Option<String>,
    pub auto: AttendanceMarks,
    pub auto_status: AttendanceStatus,
    pub status: AttendanceStatus,
    pub present: bool,
    pub completed: bool,
    pub cpu_minutes: u32,
    pub gpu_minutes: u32,
    pub checks_run: u32,
    pub submitted: bool,
    pub note: String,
    pub corrected_by: Option<Uuid>,
    pub corrected_by_name: Option<String>,
    pub confirmed_by: Option<Uuid>,
    pub confirmed_by_name: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub confirmed_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attendance {
    pub reservation_id: Uuid,
    pub title: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub confirmed_at: Option<OffsetDateTime>,
    pub confirmed_by: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finalised_at: Option<OffsetDateTime>,
    pub rows: Vec<AttendanceRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceEntry {
    pub user_id: Uuid,
    pub present: bool,
    pub completed: bool,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub confirmed: bool,
    #[serde(default)]
    pub auto_seen: Option<AttendanceMarks>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceUpdate {
    pub entries: Vec<AttendanceEntry>,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowAction {
    Confirm,
    Present,
    Absent,
    Automatic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowSeen {
    pub user_id: Uuid,
    pub present: bool,
    pub completed: bool,
    pub corrected_by: Option<Uuid>,
    pub confirmed_by: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowsRequest {
    pub action: RowAction,
    pub rows: Vec<RowSeen>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowsOutcome {
    pub attendance: Attendance,
    pub changed: Vec<Uuid>,
    pub kept: Vec<Uuid>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minute: i64) -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH + Duration::hours(500_000) + Duration::minutes(minute)
    }

    fn activity(saved: Option<i64>, failed: u32, submitted: bool) -> Activity {
        Activity {
            user: Uuid::nil(),
            last_saved_at: saved.map(at),
            checks_run: failed,
            failed_recently: failed,
            last_check_at: None,
            submitted,
            gpu_minutes: 0,
        }
    }

    #[test]
    fn nobody_seen_is_not_joined_unless_waiting() {
        assert_eq!(
            status(&StudentFacts::default(), at(0), StuckRule::default()),
            LiveStatus::NotJoined
        );
        let waiting = StudentFacts {
            waiting: true,
            ..StudentFacts::default()
        };
        assert_eq!(
            status(&waiting, at(0), StuckRule::default()),
            LiveStatus::Waiting
        );
    }

    #[test]
    fn a_student_seen_recently_is_on_cpu_and_on_gpu_once_joined_to_a_turn() {
        let cpu = StudentFacts {
            lab_joined_at: Some(at(0)),
            lab_last_seen_at: Some(at(9)),
            ..StudentFacts::default()
        };
        assert_eq!(
            status(&cpu, at(10), StuckRule::default()),
            LiveStatus::OnCpu
        );
        let planned_only = StudentFacts {
            gpu_now: Some(GpuNow {
                joined_at: None,
                last_seen_at: None,
            }),
            ..cpu
        };
        assert_eq!(
            status(&planned_only, at(10), StuckRule::default()),
            LiveStatus::OnCpu
        );
        let gpu = StudentFacts {
            gpu_now: Some(GpuNow {
                joined_at: Some(at(5)),
                last_seen_at: Some(at(10)),
            }),
            ..cpu
        };
        assert_eq!(
            status(&gpu, at(10), StuckRule::default()),
            LiveStatus::OnGpu
        );
        let waiting = StudentFacts {
            waiting: true,
            ..cpu
        };
        assert_eq!(
            status(&waiting, at(10), StuckRule::default()),
            LiveStatus::Waiting
        );
    }

    #[test]
    fn silence_or_repeated_errors_mean_stuck() {
        let quiet = StudentFacts {
            lab_joined_at: Some(at(0)),
            lab_last_seen_at: Some(at(5)),
            ..StudentFacts::default()
        };
        assert_eq!(
            status(&quiet, at(15), StuckRule::default()),
            LiveStatus::OnCpu
        );
        assert_eq!(
            status(&quiet, at(16), StuckRule::default()),
            LiveStatus::Stuck
        );
        let failing = StudentFacts {
            lab_last_seen_at: Some(at(14)),
            activity: Some(activity(Some(14), REPEATED_ERRORS, false)),
            ..quiet
        };
        assert_eq!(
            status(&failing, at(15), StuckRule::default()),
            LiveStatus::Stuck
        );
        let two_errors = StudentFacts {
            activity: Some(activity(None, REPEATED_ERRORS - 1, false)),
            ..failing
        };
        assert_eq!(
            status(&two_errors, at(15), StuckRule::default()),
            LiveStatus::OnCpu
        );
        let patient = StuckRule {
            idle_minutes: 30,
            failed_runs: 5,
            failure_window_minutes: 30,
        };
        assert_eq!(status(&quiet, at(16), patient), LiveStatus::OnCpu);
        assert_eq!(status(&quiet, at(36), patient), LiveStatus::Stuck);
        assert_eq!(status(&failing, at(15), patient), LiveStatus::OnCpu);
        let eager = StuckRule {
            failed_runs: 2,
            ..StuckRule::default()
        };
        assert_eq!(status(&two_errors, at(15), eager), LiveStatus::Stuck);
    }

    #[test]
    fn joining_and_working_is_present_joining_alone_is_only_joined() {
        let worked = StudentFacts {
            lab_joined_at: Some(at(1)),
            activity: Some(activity(Some(10), 0, false)),
            ..StudentFacts::default()
        };
        let marks = auto_attendance(&worked, 600);
        assert!(worked.joined_lab() && marks.present && !marks.completed);
        assert_eq!(
            AttendanceStatus::of(worked.joined_lab(), marks.present, marks.completed),
            AttendanceStatus::Present
        );
        let idle = StudentFacts {
            lab_joined_at: Some(at(1)),
            ..StudentFacts::default()
        };
        let marks = auto_attendance(&idle, 600);
        assert!(idle.joined_lab() && !marks.present);
        assert_eq!(
            AttendanceStatus::of(idle.joined_lab(), marks.present, marks.completed),
            AttendanceStatus::Joined
        );
        let marks = auto_attendance(&StudentFacts::default(), 0);
        assert_eq!(
            AttendanceStatus::of(false, marks.present, marks.completed),
            AttendanceStatus::Absent
        );
    }

    #[test]
    fn a_submission_finishes_the_student_and_counts_as_present_and_complete() {
        let done = StudentFacts {
            activity: Some(activity(None, REPEATED_ERRORS, true)),
            ..StudentFacts::default()
        };
        assert_eq!(
            status(&done, at(60), StuckRule::default()),
            LiveStatus::Finished
        );
        let auto = auto_attendance(&done, 600);
        assert!(auto.present && auto.completed && auto.submitted);
        assert_eq!(auto.cpu_minutes, 10);
        let absent = auto_attendance(&StudentFacts::default(), 0);
        assert!(!absent.present && !absent.completed);
    }

    #[test]
    fn free_slots_leave_out_every_overlapping_seat() {
        let taken = [
            Seat {
                share: 0,
                slot: 0,
                starts_at: at(0),
                ends_at: at(30),
            },
            Seat {
                share: 0,
                slot: 2,
                starts_at: at(30),
                ends_at: at(60),
            },
            Seat {
                share: 1,
                slot: 1,
                starts_at: at(0),
                ends_at: at(60),
            },
        ];
        assert_eq!(free_slots(&taken, 0, at(10), at(20)), [1, 2, 3]);
        assert_eq!(free_slots(&taken, 0, at(25), at(35)), [1, 3]);
        assert_eq!(
            free_slots(&taken, 0, at(30), at(30) + Duration::seconds(1)),
            [0, 1, 3]
        );
        assert_eq!(free_slots(&taken, 1, at(0), at(60)), [0, 2, 3]);
    }

    #[test]
    fn counts_add_up_by_status() {
        let student = |status| LiveStudent {
            user_id: Uuid::nil(),
            name: String::new(),
            roll_number: None,
            status,
            waiting: false,
            turn: None,
            last_active_at: None,
            checks_run: 0,
            failed_recently: 0,
            submitted: false,
            gpu_minutes: 0,
        };
        let counts = LiveCounts::of(&[
            student(LiveStatus::OnGpu),
            student(LiveStatus::OnGpu),
            student(LiveStatus::Stuck),
            student(LiveStatus::NotJoined),
        ]);
        assert_eq!(counts.on_gpu, 2);
        assert_eq!(counts.stuck, 1);
        assert_eq!(counts.not_joined, 1);
        assert_eq!(counts.finished, 0);
    }
}
