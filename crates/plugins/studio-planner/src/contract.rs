use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Device {
    Cpu,
    Gpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiHelp {
    #[default]
    Full,
    Hints,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Experiment {
    pub id: Uuid,
    pub lab_id: Uuid,
    pub lab_version: i32,
    pub position: i32,
    pub title: String,
    pub aim: String,
    pub instructions: String,
    pub required_names: Vec<String>,
    pub device: Device,
    pub minutes: u32,
    pub dataset_id: Option<String>,
    pub marks: u32,
    pub ai_help: AiHelp,
    pub has_solution: bool,
    pub has_checks: bool,
    pub measured: Option<Measurement>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measurement {
    pub seconds: u32,
    pub memory_mb: Option<u32>,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuRole {
    StudentLab,
    Research,
    AiAnswers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMode {
    Automatic,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Block,
    Lab,
    CatchUp,
    Practice,
    Personal,
}

impl Kind {
    pub fn priority(self) -> u8 {
        match self {
            Self::Block => 0,
            Self::Lab => 1,
            Self::CatchUp => 2,
            Self::Practice => 3,
            Self::Personal => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Requested,
    Confirmed,
    Declined,
    Cancelled,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnState {
    Planned,
    Notified,
    Active,
    Finished,
    Released,
    Missed,
    Cancelled,
}

impl TurnState {
    pub fn holds_seat(self) -> bool {
        matches!(self, Self::Planned | Self::Notified | Self::Active)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reservation {
    pub id: Uuid,
    pub kind: Kind,
    pub state: State,
    pub title: String,
    pub cohort_id: Option<Uuid>,
    pub assignment_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
    pub students: u32,
    pub gpu_minutes_needed: u32,
    pub gpu_minutes_offered: u32,
    pub slots_per_student: u8,
    pub series_id: Option<Uuid>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub id: Uuid,
    pub reservation_id: Uuid,
    pub group: Option<u32>,
    pub experiment_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub share_id: String,
    pub slot: u8,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
    pub state: TurnState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabRequest {
    pub cohort_id: Uuid,
    pub assignment_id: Option<Uuid>,
    pub lab_id: Uuid,
    pub lab_version: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    pub minutes: u32,
    pub repeat_weeks: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalRequest {
    pub kind: Kind,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    pub minutes: u32,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockRequest {
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Decision {
    Approved,
    NeedsAdmin { reason: String },
    Alternatives { options: Vec<Alternative> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Alternative {
    OtherTime {
        #[serde(with = "time::serde::rfc3339")]
        starts_at: OffsetDateTime,
    },
    LongerLab {
        minutes: u32,
    },
    SmallerGroups {
        students_per_share: u32,
    },
    AskAdmin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanPreview {
    pub reservations: Vec<Reservation>,
    pub groups: u32,
    pub turn_minutes: u32,
    pub gpu_minutes_per_student: u32,
    pub seats: u32,
    pub decision: Decision,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRule {
    pub role_key: String,
    pub mode: ApprovalMode,
    pub threshold_percent: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecideRequest {
    pub approve: bool,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub override_blocks: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelRequest {
    pub reason: String,
}
