//! Lab attendance and class work for reports, for plugins that do not own those records.
//!
//! The planner owns lab sessions and attendance marks; grading owns marks; chat owns the
//! counts of AI-written notebook cells. Reports read them through [`ClassRecords`] instead of
//! reading those plugins' tables.

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

/// How a student's attendance at one lab session was marked.
///
/// ```
/// use studio_ports::class_records::Mark;
///
/// assert!(Mark::Completed.attended());
/// assert!(!Mark::Joined.attended());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    /// Submitted the lab work during the session.
    Completed,
    /// Joined and worked during the session.
    Present,
    /// Joined but did no work.
    Joined,
    /// Neither joined nor worked.
    Absent,
}

impl Mark {
    /// The mark that counts: completed over present over joined over absent.
    pub fn of(joined: bool, present: bool, completed: bool) -> Self {
        if completed {
            Self::Completed
        } else if present {
            Self::Present
        } else if joined {
            Self::Joined
        } else {
            Self::Absent
        }
    }

    /// Whether the mark counts as attending: present or completed.
    pub fn attended(self) -> bool {
        matches!(self, Self::Completed | Self::Present)
    }
}

/// One student's mark at one session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudentMark {
    /// The student.
    pub user_id: Uuid,
    /// The student's name in the batch.
    pub name: String,
    /// The roll number, when the batch has one for the student.
    pub roll_number: Option<String>,
    /// The mark that counts.
    pub mark: Mark,
    /// Whether a mentor changed the automatic mark.
    pub corrected: bool,
    /// GPU minutes the student used during the session.
    pub gpu_minutes: u32,
}

/// A booked lab session of one batch, with every mark recorded for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabSession {
    /// The booking.
    pub reservation_id: Uuid,
    /// The batch the lab was booked for.
    pub batch_id: Uuid,
    /// The batch's name.
    pub batch_name: String,
    /// The lab, when the booking names one.
    pub lab_id: Option<Uuid>,
    /// The session's title.
    pub title: String,
    /// When the session starts.
    pub starts_at: OffsetDateTime,
    /// When the session ends.
    pub ends_at: OffsetDateTime,
    /// GPU minutes planned for the session's students.
    pub planned_gpu_minutes: u32,
    /// Whether the marks are final.
    pub finalised: bool,
    /// The marks.
    pub students: Vec<StudentMark>,
}

/// What one student did in one lab, across all sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudentWork {
    /// The student.
    pub user_id: Uuid,
    /// The lab.
    pub lab_id: Uuid,
    /// Points earned on the best graded submission.
    pub points_earned: u32,
    /// Points possible on that submission; zero when nothing was graded.
    pub points_possible: u32,
    /// Check runs that failed or timed out.
    pub failed_checks: u32,
    /// Notebook cells written by AI.
    pub ai_written_cells: u32,
    /// All notebook cells counted.
    pub total_cells: u32,
}

/// A batch reports can cover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchName {
    /// The batch.
    pub id: Uuid,
    /// The batch's name.
    pub name: String,
}

/// Why records could not be read.
#[derive(Debug, Error)]
#[error("class records could not be read: {0}")]
pub struct ClassRecordsError(pub String);

/// Reads lab sessions, attendance and class work.
///
/// ```
/// use studio_ports::class_records::{ClassRecords, NoClassRecords};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let now = time::OffsetDateTime::UNIX_EPOCH;
/// assert!(NoClassRecords.sessions(None, now, now).await?.is_empty());
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait ClassRecords: Send + Sync {
    /// The batches `mentor` teaches now, or every batch when `None`, by name.
    async fn batches(&self, mentor: Option<Uuid>) -> Result<Vec<BatchName>, ClassRecordsError>;

    /// Lab sessions starting in `[from, to)`, of `batches` or of every batch when `None`.
    async fn sessions(
        &self,
        batches: Option<&[Uuid]>,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<LabSession>, ClassRecordsError>;

    /// The work of each `(student, lab)` pair.
    async fn work(&self, pairs: &[(Uuid, Uuid)]) -> Result<Vec<StudentWork>, ClassRecordsError>;
}

/// Records for a host that keeps none.
pub struct NoClassRecords;

#[async_trait]
impl ClassRecords for NoClassRecords {
    async fn batches(&self, _mentor: Option<Uuid>) -> Result<Vec<BatchName>, ClassRecordsError> {
        Ok(Vec::new())
    }

    async fn sessions(
        &self,
        _batches: Option<&[Uuid]>,
        _from: OffsetDateTime,
        _to: OffsetDateTime,
    ) -> Result<Vec<LabSession>, ClassRecordsError> {
        Ok(Vec::new())
    }

    async fn work(&self, _pairs: &[(Uuid, Uuid)]) -> Result<Vec<StudentWork>, ClassRecordsError> {
        Ok(Vec::new())
    }
}
