use std::fmt;
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::roster::Enrolment;
use crate::teachers::Teacher;

const MAX_NAME_CHARS: usize = 80;
const MAX_PROGRAMME_CHARS: usize = 60;
const YEARS_OF_STUDY: RangeInclusive<i16> = 1..=5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub(crate) struct CohortId(Uuid);

impl CohortId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    pub(crate) fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    pub(crate) fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for CohortId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Deserialize)]
pub(crate) struct CohortDraft {
    name: String,
    #[serde(default)]
    programme: Option<String>,
    year_of_study: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NewCohort {
    pub name: String,
    pub programme: Option<String>,
    pub year_of_study: i16,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum InvalidCohort {
    #[error("Give the batch a name, such as Year 3 Batch 1 (AIML).")]
    BlankName,
    #[error("The batch name is longer than {MAX_NAME_CHARS} characters. Shorten it.")]
    NameTooLong,
    #[error("The programme is longer than {MAX_PROGRAMME_CHARS} characters. Shorten it.")]
    ProgrammeTooLong,
    #[error("The year of study must be from 1 to 5; {0} is outside that range.")]
    YearOutOfRange(i64),
}

impl TryFrom<CohortDraft> for NewCohort {
    type Error = InvalidCohort;

    fn try_from(draft: CohortDraft) -> Result<Self, Self::Error> {
        let name = collapse_spaces(&draft.name);
        let programme = draft
            .programme
            .map(|programme| collapse_spaces(&programme))
            .filter(|programme| !programme.is_empty());
        if name.is_empty() {
            return Err(InvalidCohort::BlankName);
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(InvalidCohort::NameTooLong);
        }
        if programme
            .as_ref()
            .is_some_and(|programme| programme.chars().count() > MAX_PROGRAMME_CHARS)
        {
            return Err(InvalidCohort::ProgrammeTooLong);
        }
        let year_of_study = i16::try_from(draft.year_of_study)
            .ok()
            .filter(|year| YEARS_OF_STUDY.contains(year))
            .ok_or(InvalidCohort::YearOutOfRange(draft.year_of_study))?;
        Ok(Self {
            name,
            programme,
            year_of_study,
        })
    }
}

fn collapse_spaces(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct FacultyMember {
    pub id: Uuid,
    pub display_name: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CohortSummary {
    pub id: CohortId,
    pub name: String,
    pub programme: Option<String>,
    pub year_of_study: i16,
    pub enrolled: i64,
    pub faculty: Vec<Teacher>,
}

#[derive(Debug, Serialize)]
pub(crate) struct CohortList {
    pub cohorts: Vec<CohortSummary>,
}

#[derive(Debug, Serialize)]
pub(crate) struct CohortRoster {
    pub cohort: CohortSummary,
    pub enrolments: Vec<Enrolment>,
}

#[cfg(test)]
mod tests {
    use super::{CohortDraft, InvalidCohort, NewCohort};

    fn draft(name: &str, programme: &str, year_of_study: i64) -> CohortDraft {
        CohortDraft {
            name: name.to_owned(),
            programme: Some(programme.to_owned()),
            year_of_study,
        }
    }

    #[test]
    fn tidies_the_spacing_of_a_new_batch() {
        assert_eq!(
            NewCohort::try_from(draft("  Year 3   Batch 1 ", " CSE  AIML", 3)),
            Ok(NewCohort {
                name: "Year 3 Batch 1".to_owned(),
                programme: Some("CSE AIML".to_owned()),
                year_of_study: 3,
            })
        );
    }

    #[test]
    fn refuses_a_batch_without_a_name() {
        assert_eq!(
            NewCohort::try_from(draft(" ", "CSE AIML", 3)),
            Err(InvalidCohort::BlankName)
        );
    }

    #[test]
    fn an_elective_batch_needs_no_programme() {
        assert_eq!(
            NewCohort::try_from(draft("Elective: Speech AI", "  ", 3))
                .map(|cohort| cohort.programme),
            Ok(None)
        );
    }

    #[test]
    fn refuses_a_year_of_study_outside_one_to_five() {
        for year in [0, 6, i64::from(i16::MAX) + 1] {
            assert_eq!(
                NewCohort::try_from(draft("Year 3 Batch 1", "CSE AIML", year)),
                Err(InvalidCohort::YearOutOfRange(year))
            );
        }
    }
}
