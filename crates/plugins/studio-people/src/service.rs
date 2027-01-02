use sqlx::PgPool;
use sqlx::error::DatabaseError;
use studio_auth::roles::{self, Actor, Holders, NewAssignment, RoleError};
use studio_auth::service as accounts;
use studio_auth::user::UserId;
use studio_db::audit::{AuditId, NewAuditEvent};
use studio_plugin::{Caller, Catalogue, Permission, Reach, Scope};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::cohort::{
    CohortDraft, CohortId, CohortList, CohortRoster, CohortSummary, FacultyMember, NewCohort,
};
use crate::error::PeopleError;
use crate::person::{self, ListedUser, Teaches};
use crate::plan::{RosterReport, plan};
use crate::roster;
use crate::store::{self, CohortRow};
use crate::teachers::{TeacherDraft, Teachers, TeachingRole};
use crate::{IMPORT_ROSTER, TEACH, VIEW_ROSTER};

pub(crate) async fn people(
    pool: &PgPool,
    now: OffsetDateTime,
) -> Result<Vec<ListedUser>, PeopleError> {
    let users = accounts::users(pool).await?;
    let enrolled = store::enrolled_cohort_names(pool).await?;
    let teachers = Teachers::load(pool, now).await?;
    let taught = store::cohorts(pool)
        .await?
        .into_iter()
        .flat_map(|row| {
            teachers.of(row.id).into_iter().map(move |teacher| Teaches {
                faculty_id: teacher.id,
                cohort: row.name.clone(),
            })
        })
        .collect();
    Ok(person::people(users, enrolled, taught))
}

pub(crate) async fn set_disabled(
    pool: &PgPool,
    caller: &Caller,
    user: UserId,
    disabled: bool,
    now: OffsetDateTime,
) -> Result<(), PeopleError> {
    if disabled && caller.user().as_uuid() == user.as_uuid() {
        return Err(PeopleError::DisablingYourself);
    }
    if accounts::set_disabled(pool, user, disabled, now).await? {
        Ok(())
    } else {
        Err(PeopleError::PersonNotFound(user.as_uuid()))
    }
}

pub(crate) async fn faculty(pool: &PgPool) -> Result<Vec<FacultyMember>, PeopleError> {
    let teaching = accounts::roles_granting(pool, TEACH).await?;
    Ok(accounts::users(pool)
        .await?
        .into_iter()
        .filter(|user| user.holds_any(&teaching))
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
            if error
                .as_database_error()
                .is_some_and(DatabaseError::is_unique_violation)
            {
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

pub(crate) async fn cohorts_within(
    pool: &PgPool,
    reach: Option<&Reach>,
    now: OffsetDateTime,
) -> Result<CohortList, PeopleError> {
    let teachers = Teachers::load(pool, now).await?;
    let cohorts = store::cohorts(pool)
        .await?
        .into_iter()
        .filter(|row| reach.is_some_and(|reach| reach.covers(Scope::Batch(row.id.as_uuid()))))
        .map(|row| summary(row, &teachers))
        .collect();
    Ok(CohortList { cohorts })
}

pub(crate) async fn cohort_roster(
    pool: &PgPool,
    id: CohortId,
    caller: &Caller,
    now: OffsetDateTime,
) -> Result<CohortRoster, PeopleError> {
    let row = reachable(pool, id, caller, VIEW_ROSTER).await?;
    let enrolments = store::enrolments(pool, id).await?;
    let teachers = Teachers::load(pool, now).await?;
    Ok(CohortRoster {
        cohort: summary(row, &teachers),
        enrolments,
    })
}

pub(crate) async fn preview_roster(
    pool: &PgPool,
    id: CohortId,
    caller: &Caller,
    csv: &str,
) -> Result<RosterReport, PeopleError> {
    reachable(pool, id, caller, IMPORT_ROSTER).await?;
    let roster = roster::parse(csv)?;
    let enrolled = store::enrolments(pool, id).await?;
    Ok(plan(&roster, &enrolled).report())
}

pub(crate) async fn import_roster(
    pool: &PgPool,
    id: CohortId,
    caller: &Caller,
    csv: &str,
    now: OffsetDateTime,
) -> Result<RosterReport, PeopleError> {
    reachable(pool, id, caller, IMPORT_ROSTER).await?;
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

pub(crate) async fn remove_student(
    pool: &PgPool,
    id: CohortId,
    actor: &Actor<'_>,
    roll_number: &str,
    now: OffsetDateTime,
) -> Result<(), PeopleError> {
    let cohort = reachable(pool, id, actor.caller, IMPORT_ROSTER).await?;
    let mut transaction = pool.begin().await?;
    let (name, email) = store::delete_enrolment(&mut *transaction, id, roll_number)
        .await?
        .ok_or_else(|| PeopleError::NotOnClassList(roll_number.to_owned()))?;
    let account = accounts::user_with_email(pool, &email).await?;
    let audit = AuditId::generate();
    studio_db::store::begin_audit(
        &mut *transaction,
        &NewAuditEvent {
            id: audit,
            request_id: actor.request_id,
            actor: Some(actor.caller.user().as_uuid()),
            method: "STUDENT_REMOVED",
            path: &format!("/api/people/cohorts/{}/students", id.as_uuid()),
            plugin: Some("people"),
            at: now,
        },
    )
    .await?;
    studio_db::store::describe_audit(
        &mut *transaction,
        audit,
        account,
        &format!(
            "Removed {name} (roll number {roll_number}, {email}) from {}. Their submissions, grades and notebooks are kept.",
            cohort.name
        ),
    )
    .await?;
    studio_db::store::finish_audit(&mut *transaction, audit, 204, now).await?;
    transaction.commit().await?;
    Ok(())
}

pub(crate) async fn assign_teacher(
    pool: &PgPool,
    actor: &Actor<'_>,
    catalogue: &Catalogue,
    id: CohortId,
    person: Uuid,
    draft: TeacherDraft,
    now: OffsetDateTime,
) -> Result<(), PeopleError> {
    if store::cohort(pool, id).await?.is_none() {
        return Err(PeopleError::CohortNotFound(id));
    }
    let user = accounts::users(pool)
        .await?
        .into_iter()
        .find(|user| user.id.as_uuid() == person)
        .ok_or(PeopleError::PersonNotFound(person))?;
    if draft.role == TeachingRole::Teacher
        && !user.holds_any(&accounts::roles_granting(pool, TEACH).await?)
    {
        return Err(PeopleError::NotFaculty(user.display_name));
    }
    let assignment = NewAssignment {
        user: user.id,
        role: draft.role.id(pool).await?,
        scope: Some(Scope::Batch(id.as_uuid())),
        expires_at: draft.until,
    };
    match roles::assign(pool, actor, catalogue, assignment, now).await {
        Ok(_) | Err(RoleError::AlreadyHolds(_)) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn unassign_teacher(
    pool: &PgPool,
    actor: &Actor<'_>,
    catalogue: &Catalogue,
    id: CohortId,
    person: Uuid,
    now: OffsetDateTime,
) -> Result<(), PeopleError> {
    let batch = Some(Scope::Batch(id.as_uuid()));
    for held in roles::holders(pool, Holders::OfPerson(UserId::from_uuid(person))).await? {
        if held.scope == batch && TeachingRole::of(held.role.key.as_str()).is_some() {
            roles::unassign(pool, actor, catalogue, held.id, now).await?;
        }
    }
    Ok(())
}

async fn reachable(
    pool: &PgPool,
    id: CohortId,
    caller: &Caller,
    permission: Permission,
) -> Result<CohortRow, PeopleError> {
    let row = store::cohort(pool, id)
        .await?
        .ok_or(PeopleError::CohortNotFound(id))?;
    let batch = Scope::Batch(id.as_uuid());
    if caller.holds_on(permission, batch) {
        Ok(row)
    } else if caller.holds_on(VIEW_ROSTER, batch) {
        Err(PeopleError::ReadOnlyRoster(row.name))
    } else {
        Err(PeopleError::NotTeaching(row.name))
    }
}

fn summary(row: CohortRow, teachers: &Teachers) -> CohortSummary {
    CohortSummary {
        faculty: teachers.of(row.id),
        id: row.id,
        name: row.name,
        programme: row.programme,
        year_of_study: row.year_of_study,
        enrolled: row.enrolled,
    }
}
