use std::sync::Mutex;

use async_trait::async_trait;
use time::OffsetDateTime;
use uuid::Uuid;

use super::lock;
use crate::class_records::{ClassRecords, ClassRecordsError, LabSession, StudentWork};

/// Class records held in memory.
///
/// ```
/// use studio_ports::class_records::ClassRecords;
/// use studio_ports::fakes::InMemoryClassRecords;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let records = InMemoryClassRecords::new();
/// assert!(records.work(&[], &[]).await?.is_empty());
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct InMemoryClassRecords {
    sessions: Mutex<Vec<LabSession>>,
    work: Mutex<Vec<StudentWork>>,
}

impl InMemoryClassRecords {
    /// No records yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a session with its marks.
    pub fn hold(&self, session: LabSession) {
        lock(&self.sessions).push(session);
    }

    /// Adds a student's work in a lab.
    pub fn did(&self, work: StudentWork) {
        lock(&self.work).push(work);
    }
}

#[async_trait]
impl ClassRecords for InMemoryClassRecords {
    async fn sessions(
        &self,
        batches: Option<&[Uuid]>,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<LabSession>, ClassRecordsError> {
        Ok(lock(&self.sessions)
            .iter()
            .filter(|session| batches.is_none_or(|batches| batches.contains(&session.batch_id)))
            .filter(|session| from <= session.starts_at && session.starts_at < to)
            .cloned()
            .collect())
    }

    async fn work(
        &self,
        students: &[Uuid],
        labs: &[Uuid],
    ) -> Result<Vec<StudentWork>, ClassRecordsError> {
        Ok(lock(&self.work)
            .iter()
            .filter(|work| students.contains(&work.user_id) && labs.contains(&work.lab_id))
            .cloned()
            .collect())
    }
}
