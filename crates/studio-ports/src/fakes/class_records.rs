use std::sync::Mutex;

use async_trait::async_trait;
use time::OffsetDateTime;
use uuid::Uuid;

use super::lock;
use crate::class_records::{BatchName, ClassRecords, ClassRecordsError, LabSession, StudentWork};

/// Class records held in memory.
///
/// ```
/// use studio_ports::class_records::ClassRecords;
/// use studio_ports::fakes::InMemoryClassRecords;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let records = InMemoryClassRecords::new();
/// assert_eq!(records.work(&[]).await?, Vec::new());
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct InMemoryClassRecords {
    batches: Mutex<Vec<(BatchName, Vec<Uuid>)>>,
    sessions: Mutex<Vec<LabSession>>,
    work: Mutex<Vec<StudentWork>>,
}

impl InMemoryClassRecords {
    /// No records yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a batch and the mentors who teach it.
    pub fn batch(&self, id: Uuid, name: &str, mentors: &[Uuid]) {
        let mut batches = lock(&self.batches);
        if let Some((_, known)) = batches.iter_mut().find(|(batch, _)| batch.id == id) {
            known.extend_from_slice(mentors);
        } else {
            batches.push((
                BatchName {
                    id,
                    name: name.to_owned(),
                },
                mentors.to_vec(),
            ));
        }
    }

    /// Stops `mentor` teaching every batch.
    pub fn revoke(&self, mentor: Uuid) {
        for (_, mentors) in lock(&self.batches).iter_mut() {
            mentors.retain(|known| *known != mentor);
        }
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
    async fn batches(&self, mentor: Option<Uuid>) -> Result<Vec<BatchName>, ClassRecordsError> {
        Ok(lock(&self.batches)
            .iter()
            .filter(|(_, mentors)| mentor.is_none_or(|mentor| mentors.contains(&mentor)))
            .map(|(batch, _)| batch.clone())
            .collect())
    }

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

    async fn work(&self, pairs: &[(Uuid, Uuid)]) -> Result<Vec<StudentWork>, ClassRecordsError> {
        Ok(lock(&self.work)
            .iter()
            .filter(|work| pairs.contains(&(work.user_id, work.lab_id)))
            .cloned()
            .collect())
    }
}
