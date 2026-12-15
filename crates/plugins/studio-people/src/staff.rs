use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use studio_auth::persona::Persona;
use studio_auth::service as accounts;
use studio_plugin::{Caller, PluginState, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::PeopleError;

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
    if person.holds(Persona::Faculty) {
        Ok(())
    } else {
        Err(PeopleError::NoStaffDetails(person.display_name))
    }
}

async fn read(pool: &PgPool, user: Uuid) -> Result<StaffDetails, PeopleError> {
    let row = sqlx::query(
        "SELECT employee_id, department, phone FROM people_staff_details WHERE user_id = $1",
    )
    .bind(user)
    .fetch_optional(pool)
    .await?;
    Ok(match row {
        Some(row) => StaffDetails {
            employee_id: row.try_get("employee_id")?,
            department: row.try_get("department")?,
            phone: row.try_get("phone")?,
        },
        None => StaffDetails::default(),
    })
}

async fn write(
    pool: &PgPool,
    user: Uuid,
    by: Uuid,
    details: StaffDetails,
    now: OffsetDateTime,
) -> Result<StaffDetails, PeopleError> {
    let details = details.checked()?;
    sqlx::query(
        "INSERT INTO people_staff_details (user_id, employee_id, department, phone, updated_at, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (user_id) DO UPDATE SET employee_id = EXCLUDED.employee_id,
             department = EXCLUDED.department, phone = EXCLUDED.phone,
             updated_at = EXCLUDED.updated_at, updated_by = EXCLUDED.updated_by",
    )
    .bind(user)
    .bind(&details.employee_id)
    .bind(&details.department)
    .bind(&details.phone)
    .bind(now)
    .bind(by)
    .execute(pool)
    .await?;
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
    Json(details): Json<StaffDetails>,
) -> Result<Json<StaffDetails>, Problem> {
    let me = caller.user().as_uuid();
    faculty_member(state.db.pool(), me).await?;
    Ok(Json(
        write(state.db.pool(), me, me, details, state.clock.now()).await?,
    ))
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
    Path(user): Path<Uuid>,
    Json(details): Json<StaffDetails>,
) -> Result<Json<StaffDetails>, Problem> {
    faculty_member(state.db.pool(), user).await?;
    Ok(Json(
        write(
            state.db.pool(),
            user,
            caller.user().as_uuid(),
            details,
            state.clock.now(),
        )
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::StaffDetails;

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
