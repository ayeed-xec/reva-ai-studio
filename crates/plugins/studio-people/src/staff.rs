use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_auth::service as accounts;
use studio_db::audit::{AuditId, NewAuditEvent};
use studio_plugin::{Caller, PluginState, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::PeopleError;
use crate::{TEACH, store};

#[derive(Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct StaffDetails {
    #[serde(default)]
    employee_id: Option<String>,
    #[serde(default)]
    department: Option<String>,
    #[serde(default)]
    phone: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum InvalidDetails {
    #[error(
        "The employee ID may use letters, numbers, - and /, start with a letter or number, and be at most 32 characters."
    )]
    EmployeeId,
    #[error("The department name must be 1 to 100 characters with no line breaks.")]
    Department,
    #[error(
        "The phone number must have 6 to 15 digits. It may start with + and use spaces or - between digits."
    )]
    Phone,
}

pub(crate) fn problem(error: &PeopleError) -> Problem {
    match error {
        PeopleError::NoStaffDetails(name) => Problem::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "not_faculty",
            format!("{name} is not a mentor, so has no employee ID, department or phone."),
        ),
        other => Problem::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_staff_details",
            other.to_string(),
        ),
    }
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

impl StaffDetails {
    fn checked(self) -> Result<Self, InvalidDetails> {
        let employee_id = blank_to_none(self.employee_id);
        let department = blank_to_none(self.department);
        let phone = blank_to_none(self.phone);
        if let Some(id) = &employee_id {
            let mut chars = id.chars();
            let first_ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric());
            let rest_ok = chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '/');
            if !first_ok || !rest_ok || id.len() > 32 {
                return Err(InvalidDetails::EmployeeId);
            }
        }
        if let Some(name) = &department
            && (name.chars().count() > 100 || name.chars().any(char::is_control))
        {
            return Err(InvalidDetails::Department);
        }
        if let Some(number) = &phone {
            let body = number.strip_prefix('+').unwrap_or(number);
            let digits = body.chars().filter(char::is_ascii_digit).count();
            let shape_ok = body.chars().next().is_some_and(|c| c.is_ascii_digit())
                && body
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == ' ' || c == '-');
            if !shape_ok || !(6..=15).contains(&digits) || body.len() > 20 {
                return Err(InvalidDetails::Phone);
            }
        }
        Ok(Self {
            employee_id,
            department,
            phone,
        })
    }
}

async fn faculty_member(pool: &PgPool, user: Uuid) -> Result<(), PeopleError> {
    let person = accounts::users(pool)
        .await?
        .into_iter()
        .find(|person| person.id.as_uuid() == user)
        .ok_or(PeopleError::PersonNotFound(user))?;
    if person.holds_any(&accounts::roles_granting(pool, TEACH).await?) {
        Ok(())
    } else {
        Err(PeopleError::NoStaffDetails(person.display_name))
    }
}

async fn read(pool: &PgPool, user: Uuid) -> Result<StaffDetails, PeopleError> {
    Ok(store::staff_details(pool, user)
        .await?
        .map(|(employee_id, department, phone)| StaffDetails {
            employee_id,
            department,
            phone,
        })
        .unwrap_or_default())
}

pub(crate) fn changes(before: &StaffDetails, after: &StaffDetails) -> Vec<String> {
    let shown = |value: &Option<String>| value.clone().unwrap_or_else(|| "(blank)".to_owned());
    [
        ("Employee ID", &before.employee_id, &after.employee_id),
        ("Department", &before.department, &after.department),
        ("Phone", &before.phone, &after.phone),
    ]
    .into_iter()
    .filter(|(_, old, new)| old != new)
    .map(|(field, old, new)| format!("{field}: {} → {}", shown(old), shown(new)))
    .collect()
}

fn request_id(headers: &HeaderMap) -> String {
    headers
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

struct Edit<'a> {
    user: Uuid,
    by: Uuid,
    path: &'a str,
    request_id: &'a str,
    now: OffsetDateTime,
}

async fn write(
    pool: &PgPool,
    edit: Edit<'_>,
    details: StaffDetails,
) -> Result<StaffDetails, PeopleError> {
    let details = details.checked()?;
    let mut work = pool.begin().await?;
    let before = store::staff_details_for_update(&mut work, edit.user)
        .await?
        .map(|(employee_id, department, phone)| StaffDetails {
            employee_id,
            department,
            phone,
        })
        .unwrap_or_default();
    store::save_staff_details(
        &mut *work,
        edit.user,
        edit.by,
        [&details.employee_id, &details.department, &details.phone],
        edit.now,
    )
    .await?;
    let changed = changes(&before, &details);
    if !changed.is_empty() {
        let id = AuditId::generate();
        studio_db::store::begin_audit(
            &mut *work,
            &NewAuditEvent {
                id,
                request_id: edit.request_id,
                actor: Some(edit.by),
                method: "STAFF_DETAILS",
                path: edit.path,
                plugin: Some("people"),
                at: edit.now,
            },
        )
        .await?;
        studio_db::store::describe_audit(
            &mut *work,
            id,
            Some(edit.user),
            &format!("Changed staff details: {}", changed.join("; ")),
        )
        .await?;
        studio_db::store::finish_audit(&mut *work, id, 200, edit.now).await?;
    }
    work.commit().await?;
    Ok(details)
}

pub(crate) async fn mine(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<StaffDetails>, Problem> {
    let me = caller.user().as_uuid();
    faculty_member(state.db.pool(), me).await?;
    Ok(Json(read(state.db.pool(), me).await?))
}

pub(crate) async fn save_mine(
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    Json(details): Json<StaffDetails>,
) -> Result<Json<StaffDetails>, Problem> {
    let me = caller.user().as_uuid();
    faculty_member(state.db.pool(), me).await?;
    let request = request_id(&headers);
    let edit = Edit {
        user: me,
        by: me,
        path: "/api/people/me/staff-details",
        request_id: &request,
        now: state.clock.now(),
    };
    Ok(Json(write(state.db.pool(), edit, details).await?))
}

pub(crate) async fn of_person(
    State(state): State<PluginState>,
    Path(user): Path<Uuid>,
) -> Result<Json<StaffDetails>, Problem> {
    faculty_member(state.db.pool(), user).await?;
    Ok(Json(read(state.db.pool(), user).await?))
}

pub(crate) async fn save_for_person(
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    Path(user): Path<Uuid>,
    Json(details): Json<StaffDetails>,
) -> Result<Json<StaffDetails>, Problem> {
    faculty_member(state.db.pool(), user).await?;
    let request = request_id(&headers);
    let path = format!("/api/people/users/{user}/staff-details");
    let edit = Edit {
        user,
        by: caller.user().as_uuid(),
        path: &path,
        request_id: &request,
        now: state.clock.now(),
    };
    Ok(Json(write(state.db.pool(), edit, details).await?))
}

#[cfg(test)]
mod tests {
    use super::{StaffDetails, changes};

    #[test]
    fn lists_only_the_fields_that_changed_with_old_and_new_values() {
        let before = details("EMP-1", "Physics", "+91 98450 12345");
        let after = StaffDetails {
            department: Some("Chemistry".to_owned()),
            phone: None,
            ..details("EMP-1", "", "")
        };
        assert_eq!(
            changes(&before, &after),
            [
                "Department: Physics → Chemistry",
                "Phone: +91 98450 12345 → (blank)"
            ]
        );
        assert_eq!(changes(&after, &after), Vec::<String>::new());
    }

    fn details(employee_id: &str, department: &str, phone: &str) -> StaffDetails {
        StaffDetails {
            employee_id: Some(employee_id.to_owned()),
            department: Some(department.to_owned()),
            phone: Some(phone.to_owned()),
        }
    }

    #[test]
    fn good_details_are_kept_and_blanks_cleared() -> Result<(), super::InvalidDetails> {
        let checked = details(" EMP-0042 ", "Computer Science", "+91 98450 00000").checked()?;
        assert_eq!(
            checked,
            details("EMP-0042", "Computer Science", "+91 98450 00000")
        );
        let cleared = details("", " ", "").checked()?;
        assert_eq!(cleared, StaffDetails::default());
        Ok(())
    }

    #[test]
    fn bad_details_are_refused() {
        assert!(details("EMP 42", "CSE", "9845000000").checked().is_err());
        assert!(details("-EMP", "CSE", "9845000000").checked().is_err());
        assert!(
            details(&"A".repeat(33), "CSE", "9845000000")
                .checked()
                .is_err()
        );
        assert!(
            details("E1", &"D".repeat(101), "9845000000")
                .checked()
                .is_err()
        );
        assert!(details("E1", "CSE\nX", "9845000000").checked().is_err());
        assert!(details("E1", "CSE", "12345").checked().is_err());
        assert!(details("E1", "CSE", "call me").checked().is_err());
        assert!(details("E1", "CSE", "+1234567890123456").checked().is_err());
    }
}
