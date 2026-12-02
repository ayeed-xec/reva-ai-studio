use std::collections::HashMap;

use sqlx::PgPool;
use sqlx::error::DatabaseError;
use studio_auth::persona::Persona;
use studio_auth::service as accounts;
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::cohort::{
    CohortDraft, CohortId, CohortList, CohortRoster, CohortSummary, FacultyMember, NewCohort,
};
use crate::error::PeopleError;
use crate::person::{self, ListedUser};
use crate::plan::{RosterReport, plan};
use crate::roster;
use crate::store::{self, Assignment, CohortRow};

pub(crate) async fn people(pool: &PgPool) -> Result<Vec<ListedUser>, PeopleError> {
    let users = accounts::users(pool).await?;
    let enrolled = store::enrolled_cohort_names(pool).await?;
    let taught = store::taught_cohort_names(pool).await?;
    Ok(person::people(users, enrolled, taught))
}

pub(crate) async fn faculty(pool: &PgPool) -> Result<Vec<FacultyMember>, PeopleError> {
    Ok(accounts::users(pool)
        .await?
        .into_iter()
        .filter(|user| user.persona == Persona::Faculty)
        .map(|user| FacultyMember {
            id: user.id.as_uuid(),
            display_name: user.display_name,
        })
        .collect())
}

pub(crate) async fn create_cohort(
    pool: &PgPool,
    draft: CohortDraft,
    now: OffsetDateTime,
) -> Result<CohortSummary, PeopleError> {
    let cohort = NewCohort::try_from(draft)?;
    let id = CohortId::generate();
    store::insert_cohort(pool, id, &cohort, now)
        .await
        .map_err(|error| {
            if violates(&error, DatabaseError::is_unique_violation) {
                PeopleError::CohortNameTaken(cohort.name.clone())
            } else {
                PeopleError::Database(error)
            }
        })?;
    Ok(CohortSummary {
        id,
        name: cohort.name,
        programme: cohort.programme,
        year_of_study: cohort.year_of_study,
        enrolled: 0,
        faculty: Vec::new(),
    })
}

pub(crate) async fn cohorts(pool: &PgPool) -> Result<CohortList, PeopleError> {
    let rows = store::cohorts(pool).await?;
    let teachers = Teachers::load(pool).await?;
    Ok(teachers.list(rows))
}

pub(crate) async fn cohorts_taught_by(
    pool: &PgPool,
    faculty: UserId,
) -> Result<CohortList, PeopleError> {
    let rows = store::cohorts_taught_by(pool, faculty.as_uuid()).await?;
    let teachers = Teachers::load(pool).await?;
    Ok(teachers.list(rows))
}

pub(crate) async fn cohort_roster(
    pool: &PgPool,
    id: CohortId,
) -> Result<CohortRoster, PeopleError> {
    let row = store::cohort(pool, id)
        .await?
        .ok_or(PeopleError::CohortNotFound(id))?;
    let enrolments = store::enrolments(pool, id).await?;
    let teachers = Teachers::load(pool).await?;
    Ok(CohortRoster {
        cohort: teachers.summary(row),
        enrolments,
    })
}

pub(crate) async fn taught_cohort_roster(
    pool: &PgPool,
    id: CohortId,
    faculty: UserId,
) -> Result<CohortRoster, PeopleError> {
    if !store::teaches(pool, id, faculty.as_uuid()).await? {
        return Err(PeopleError::NotAssigned(id));
    }
    cohort_roster(pool, id).await
}

pub(crate) async fn preview_roster(
    pool: &PgPool,
    id: CohortId,
    csv: &str,
) -> Result<RosterReport, PeopleError> {
    if store::cohort(pool, id).await?.is_none() {
        return Err(PeopleError::CohortNotFound(id));
    }
    let roster = roster::parse(csv)?;
    let enrolled = store::enrolments(pool, id).await?;
    Ok(plan(&roster, &enrolled).report())
}

pub(crate) async fn import_roster(
    pool: &PgPool,
    id: CohortId,
    csv: &str,
    now: OffsetDateTime,
) -> Result<RosterReport, PeopleError> {
    let mut transaction = pool.begin().await?;
    if !store::lock_cohort(&mut *transaction, id).await? {
        return Err(PeopleError::CohortNotFound(id));
    }
    let roster = roster::parse(csv)?;
    let enrolled = store::enrolments(&mut *transaction, id).await?;
    let planned = plan(&roster, &enrolled);
    if !planned.errors.is_empty() {
        return Err(PeopleError::RosterHasErrors(planned.errors.len()));
    }
    for student in &planned.additions {
        store::insert_enrolment(&mut *transaction, Uuid::now_v7(), id, student, now).await?;
    }
    for student in &planned.updates {
        store::update_enrolment(&mut *transaction, id, student, now).await?;
    }
    transaction.commit().await?;
    Ok(planned.report())
}

pub(crate) async fn assign_faculty(
    pool: &PgPool,
    id: CohortId,
    faculty_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), PeopleError> {
    let person = accounts::users(pool)
        .await?
        .into_iter()
        .find(|user| user.id.as_uuid() == faculty_id)
        .ok_or(PeopleError::PersonNotFound(faculty_id))?;
    if person.persona != Persona::Faculty {
        return Err(PeopleError::NotFaculty(person.display_name));
    }
    store::assign_faculty(pool, id, faculty_id, now)
        .await
        .map_err(|error| {
            if violates(&error, DatabaseError::is_foreign_key_violation) {
                PeopleError::CohortNotFound(id)
            } else {
                PeopleError::Database(error)
            }
        })
}

pub(crate) async fn unassign_faculty(
    pool: &PgPool,
    id: CohortId,
    faculty_id: Uuid,
) -> Result<(), PeopleError> {
    Ok(store::unassign_faculty(pool, id, faculty_id).await?)
}

fn violates(error: &sqlx::Error, kind: fn(&dyn DatabaseError) -> bool) -> bool {
    error.as_database_error().is_some_and(kind)
}

struct Teachers {
    names: HashMap<Uuid, String>,
    assignments: Vec<Assignment>,
}

impl Teachers {
    async fn load(pool: &PgPool) -> Result<Self, PeopleError> {
        let names = accounts::users(pool)
            .await?
            .into_iter()
            .map(|user| (user.id.as_uuid(), user.display_name))
            .collect();
        let assignments = store::assignments(pool).await?;
        Ok(Self { names, assignments })
    }

    fn list(&self, rows: Vec<CohortRow>) -> CohortList {
        CohortList {
            cohorts: rows.into_iter().map(|row| self.summary(row)).collect(),
        }
    }

    fn summary(&self, row: CohortRow) -> CohortSummary {
        let faculty = self
            .assignments
            .iter()
            .filter(|assignment| assignment.cohort_id == row.id)
            .filter_map(|assignment| {
                self.names
                    .get(&assignment.faculty_id)
                    .map(|display_name| FacultyMember {
                        id: assignment.faculty_id,
                        display_name: display_name.clone(),
                    })
            })
            .collect();
        CohortSummary {
            id: row.id,
            name: row.name,
            programme: row.programme,
            year_of_study: row.year_of_study,
            enrolled: row.enrolled,
            faculty,
        }
    }
}
