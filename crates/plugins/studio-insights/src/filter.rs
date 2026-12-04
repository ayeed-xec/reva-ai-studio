use axum::http::StatusCode;
use serde::Deserialize;
use studio_plugin::Problem;
use time::format_description::well_known::Iso8601;
use time::{Date, Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

pub(crate) const IST: UtcOffset = match UtcOffset::from_hms(5, 30, 0) {
    Ok(offset) => offset,
    Err(_) => UtcOffset::UTC,
};
pub(crate) const ROLES: [&str; 5] = ["student", "faculty", "researcher", "admin", "management"];
const DEFAULT_DAYS: i64 = 29;
const MAX_RANGE_DAYS: i64 = 731;

#[derive(Deserialize, Default)]
pub(crate) struct FilterQuery {
    from: Option<String>,
    to: Option<String>,
    role: Option<String>,
    cohort: Option<String>,
    department: Option<String>,
    model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Filter {
    pub(crate) from: Date,
    pub(crate) to: Date,
    pub(crate) role: Option<String>,
    pub(crate) cohort: Option<Uuid>,
    pub(crate) department: Option<String>,
    pub(crate) model: Option<String>,
}

impl Filter {
    pub(crate) fn everyone(from: Date, to: Date) -> Self {
        Self {
            from,
            to,
            role: None,
            cohort: None,
            department: None,
            model: None,
        }
    }

    #[must_use]
    pub(crate) fn of_role(mut self, role: &str) -> Self {
        self.role = Some(role.to_owned());
        self
    }
}

fn given(value: Option<&String>) -> Option<&str> {
    value
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
}

pub(crate) fn invalid(message: impl Into<String>) -> Problem {
    Problem::new(StatusCode::BAD_REQUEST, "invalid_insights_filter", message)
}

fn date(value: Option<&String>, name: &str) -> Result<Option<Date>, Problem> {
    given(value)
        .map(|value| {
            Date::parse(value, &Iso8601::DATE).map_err(|_| {
                invalid(format!(
                    "The {name} date {value:?} is not a date; use the form 2026-12-31."
                ))
            })
        })
        .transpose()
}

impl FilterQuery {
    pub(crate) fn filter(&self, now: OffsetDateTime) -> Result<Filter, Problem> {
        let to = date(self.to.as_ref(), "end")?.unwrap_or_else(|| now.to_offset(IST).date());
        let from = date(self.from.as_ref(), "start")?
            .unwrap_or_else(|| to.saturating_sub(Duration::days(DEFAULT_DAYS)));
        if from > to {
            return Err(invalid(
                "The start date is after the end date. Choose a start on or before the end.",
            ));
        }
        if (to - from).whole_days() > MAX_RANGE_DAYS {
            return Err(invalid("Choose a range of at most two years."));
        }
        let role = given(self.role.as_ref())
            .map(|role| {
                ROLES
                    .iter()
                    .find(|known| **known == role)
                    .map(|known| (*known).to_owned())
                    .ok_or_else(|| {
                        invalid(format!(
                            "{role:?} is not a role; choose one of {}.",
                            ROLES.join(", ")
                        ))
                    })
            })
            .transpose()?;
        let cohort = given(self.cohort.as_ref())
            .map(|cohort| {
                Uuid::parse_str(cohort)
                    .map_err(|_| invalid(format!("{cohort:?} is not a batch id.")))
            })
            .transpose()?;
        Ok(Filter {
            from,
            to,
            role,
            cohort,
            department: given(self.department.as_ref()).map(str::to_owned),
            model: given(self.model.as_ref()).map(str::to_owned),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Result<OffsetDateTime, time::error::Parse> {
        OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
    }

    #[test]
    fn the_default_range_is_the_last_thirty_india_days() -> Result<(), Box<dyn std::error::Error>> {
        let filter = FilterQuery::default()
            .filter(at("2026-12-03T20:00:00Z")?)
            .map_err(|_| "the default range was refused")?;
        assert_eq!(filter.to.to_string(), "2026-12-04");
        assert_eq!(filter.from.to_string(), "2026-11-05");
        assert_eq!(filter.role, None);
        Ok(())
    }

    #[test]
    fn unknown_roles_batches_and_backwards_ranges_are_refused()
    -> Result<(), Box<dyn std::error::Error>> {
        let now = at("2026-12-04T00:00:00Z")?;
        let query = |role: Option<&str>, cohort: Option<&str>, from: Option<&str>| FilterQuery {
            role: role.map(str::to_owned),
            cohort: cohort.map(str::to_owned),
            from: from.map(str::to_owned),
            ..FilterQuery::default()
        };
        assert!(query(Some("dean"), None, None).filter(now).is_err());
        assert!(query(None, Some("batch-1"), None).filter(now).is_err());
        assert!(query(None, None, Some("2026-12-05")).filter(now).is_err());
        assert!(query(None, None, Some("2020-01-01")).filter(now).is_err());
        let fine = query(
            Some(" researcher "),
            Some(&Uuid::nil().to_string()),
            Some(""),
        )
        .filter(now)
        .map_err(|_| "a valid filter was refused")?;
        assert_eq!(fine.role.as_deref(), Some("researcher"));
        assert_eq!(fine.cohort, Some(Uuid::nil()));
        Ok(())
    }
}
