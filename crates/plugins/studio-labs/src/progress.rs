use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use serde::Serialize;
use studio_ports::roster::{BatchId, PersonId, Roster};
use studio_ports::submissions::{Stage, Submissions};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::LabError;

pub(crate) type Progress = Arc<dyn Submissions>;

const UNNAMED_BATCH: &str = "A batch that no longer exists";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Published {
    pub assignment: Uuid,
    pub batch: Uuid,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct BatchProgress {
    id: Uuid,
    name: String,
    submitted: usize,
    enrolled: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LabStatus {
    NotStarted,
    Submitted,
    Graded,
}

pub(crate) struct Names(BTreeMap<BatchId, String>);

impl Names {
    pub(crate) async fn of(
        roster: &dyn Roster,
        batches: impl IntoIterator<Item = Uuid>,
    ) -> Result<Self, LabError> {
        let batches: Vec<BatchId> = batches
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(BatchId::from_uuid)
            .collect();
        Ok(Self(roster.batch_names(&batches).await?))
    }

    pub(crate) fn name(&self, batch: Uuid) -> String {
        self.0
            .get(&BatchId::from_uuid(batch))
            .map_or_else(|| UNNAMED_BATCH.to_owned(), Clone::clone)
    }
}

pub(crate) struct Overview {
    names: Names,
    enrolled: HashMap<Uuid, (usize, BTreeSet<PersonId>)>,
    submitters: HashMap<Uuid, BTreeSet<PersonId>>,
}

impl Overview {
    pub(crate) async fn load(
        roster: &dyn Roster,
        submissions: &dyn Submissions,
        published: &[Published],
    ) -> Result<Self, LabError> {
        let batches: BTreeSet<Uuid> = published.iter().map(|entry| entry.batch).collect();
        let mut enrolled = HashMap::new();
        for &batch in &batches {
            let list = roster.students_of(BatchId::from_uuid(batch)).await?;
            let people = list.iter().filter_map(|entry| entry.person).collect();
            enrolled.insert(batch, (list.len(), people));
        }
        let assignments: Vec<Uuid> = published.iter().map(|entry| entry.assignment).collect();
        let mut submitters: HashMap<Uuid, BTreeSet<PersonId>> = HashMap::new();
        for progress in submissions.progress(&assignments).await? {
            if progress.stage.has_submitted() {
                submitters
                    .entry(progress.assignment)
                    .or_default()
                    .insert(progress.person);
            }
        }
        Ok(Self {
            names: Names::of(roster, batches).await?,
            enrolled,
            submitters,
        })
    }

    pub(crate) fn batches(&self, published: &[Published]) -> Vec<BatchProgress> {
        let mut order: Vec<Uuid> = Vec::new();
        let mut handed_in: HashMap<Uuid, BTreeSet<PersonId>> = HashMap::new();
        for entry in published {
            if !order.contains(&entry.batch) {
                order.push(entry.batch);
            }
            handed_in
                .entry(entry.batch)
                .or_default()
                .extend(self.submitters.get(&entry.assignment).into_iter().flatten());
        }
        order
            .into_iter()
            .map(|batch| {
                let (enrolled, people) = self.enrolled.get(&batch).cloned().unwrap_or_default();
                BatchProgress {
                    id: batch,
                    name: self.names.name(batch),
                    submitted: handed_in
                        .get(&batch)
                        .map_or(0, |handed| handed.intersection(&people).count()),
                    enrolled,
                }
            })
            .collect()
    }
}

pub(crate) struct OwnProgress {
    pub status: LabStatus,
    pub extended_to: Option<OffsetDateTime>,
}

pub(crate) async fn of_person(
    submissions: &dyn Submissions,
    person: PersonId,
    assignments: &[Uuid],
) -> Result<HashMap<Uuid, OwnProgress>, LabError> {
    Ok(submissions
        .progress(assignments)
        .await?
        .into_iter()
        .filter(|progress| progress.person == person)
        .map(|progress| {
            let own = OwnProgress {
                status: status(progress.stage),
                extended_to: progress.extended_to,
            };
            (progress.assignment, own)
        })
        .collect())
}

fn status(stage: Stage) -> LabStatus {
    match stage {
        Stage::NotStarted => LabStatus::NotStarted,
        Stage::Submitted => LabStatus::Submitted,
        Stage::Graded => LabStatus::Graded,
    }
}

#[cfg(test)]
mod tests {
    use studio_ports::fakes::{InMemoryRoster, InMemorySubmissions};
    use studio_ports::roster::RosterEntry;
    use studio_ports::submissions::StudentProgress;

    use super::*;

    fn entry(roll: &str, person: Option<PersonId>) -> RosterEntry {
        RosterEntry {
            roll_number: roll.to_owned(),
            display_name: roll.to_owned(),
            email: format!("{roll}@example.edu"),
            person,
        }
    }

    #[tokio::test]
    async fn counts_each_enrolled_student_who_submitted_any_version_once() -> Result<(), LabError> {
        let batch = Uuid::now_v7();
        let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
        let (asha, ravi, left) = (
            PersonId::from_uuid(Uuid::now_v7()),
            PersonId::from_uuid(Uuid::now_v7()),
            PersonId::from_uuid(Uuid::now_v7()),
        );
        let roster = InMemoryRoster::new();
        roster.name(BatchId::from_uuid(batch), "Batch 3");
        roster.enrol(BatchId::from_uuid(batch), entry("R1", Some(asha)));
        roster.enrol(BatchId::from_uuid(batch), entry("R2", Some(ravi)));
        roster.enrol(BatchId::from_uuid(batch), entry("R3", None));
        let submissions = InMemorySubmissions::new();
        for (assignment, person, stage) in [
            (first, asha, Stage::Graded),
            (second, asha, Stage::Submitted),
            (second, left, Stage::Submitted),
            (second, ravi, Stage::NotStarted),
        ] {
            submissions.record(StudentProgress {
                assignment,
                person,
                stage,
                extended_to: None,
            });
        }
        let published = [
            Published {
                assignment: first,
                batch,
            },
            Published {
                assignment: second,
                batch,
            },
        ];

        let overview = Overview::load(&roster, &submissions, &published).await?;

        assert_eq!(
            overview.batches(&published),
            [BatchProgress {
                id: batch,
                name: "Batch 3".to_owned(),
                submitted: 1,
                enrolled: 3,
            }]
        );
        Ok(())
    }

    #[tokio::test]
    async fn gives_only_the_caller_status_and_leaves_unstarted_labs_out() -> Result<(), LabError> {
        let (lab, other) = (Uuid::now_v7(), Uuid::now_v7());
        let (asha, ravi) = (
            PersonId::from_uuid(Uuid::now_v7()),
            PersonId::from_uuid(Uuid::now_v7()),
        );
        let submissions = InMemorySubmissions::new();
        submissions.record(StudentProgress {
            assignment: lab,
            person: ravi,
            stage: Stage::Graded,
            extended_to: None,
        });

        let found = of_person(&submissions, asha, &[lab, other]).await?;

        assert_eq!(found.len(), 0);
        let found = of_person(&submissions, ravi, &[lab, other]).await?;
        assert_eq!(
            found.get(&lab).map(|own| own.status),
            Some(LabStatus::Graded)
        );
        Ok(())
    }
}
