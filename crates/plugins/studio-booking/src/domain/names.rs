use std::fmt;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BookingId(Uuid);

impl BookingId {
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    pub const fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for BookingId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0.simple())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct SliceId(String);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "slice id {0:?} must be 1 to 16 capital letters and digits starting with a letter, such as S3 or R1"
)]
pub struct InvalidSliceId(pub String);

impl SliceId {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidSliceId> {
        let value = value.into();
        let mut chars = value.chars();
        let well_formed = chars.next().is_some_and(|first| first.is_ascii_uppercase())
            && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && value.len() <= 16;
        if well_formed {
            Ok(Self(value))
        } else {
            Err(InvalidSliceId(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SliceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "booking_pool", rename_all = "snake_case")]
pub enum Pool {
    Student,
    Researcher,
}

impl Pool {
    pub fn noun(self) -> &'static str {
        match self {
            Self::Student => "student",
            Self::Researcher => "researcher",
        }
    }

    pub fn pool_name(self) -> &'static str {
        match self {
            Self::Student => "student pool",
            Self::Researcher => "research pool",
        }
    }

    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Student => Self::Researcher,
            Self::Researcher => Self::Student,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Minutes(u32);

impl Minutes {
    pub const ZERO: Self = Self(0);

    pub const fn new(minutes: u32) -> Self {
        Self(minutes)
    }

    pub const fn get(self) -> u32 {
        self.0
    }

    pub fn of(duration: Duration) -> Self {
        Self(u32::try_from(duration.whole_minutes().max(0)).unwrap_or(u32::MAX))
    }

    pub fn between(from: OffsetDateTime, to: OffsetDateTime) -> Self {
        Self::of(to - from)
    }

    #[must_use]
    pub fn saturating_add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    #[must_use]
    pub fn saturating_sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

impl fmt::Display for Minutes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (hours, minutes) = (self.0 / 60, self.0 % 60);
        match (hours, minutes) {
            (0, minutes) => write!(formatter, "{minutes} min"),
            (hours, 0) => write!(formatter, "{hours} h"),
            (hours, minutes) => write!(formatter, "{hours} h {minutes} min"),
        }
    }
}

#[cfg(test)]
mod tests {
    use time::{Duration, OffsetDateTime};

    use super::{Minutes, SliceId};

    #[test]
    fn slice_ids_are_short_capitalised_names() {
        assert!(SliceId::new("S3").is_ok());
        assert!(SliceId::new("R12").is_ok());
        assert!(SliceId::new("s3").is_err());
        assert!(SliceId::new("3S").is_err());
        assert!(SliceId::new("").is_err());
        assert!(SliceId::new("S".repeat(17)).is_err());
    }

    #[test]
    fn minutes_between_count_whole_minutes_and_never_go_negative() {
        let start = OffsetDateTime::UNIX_EPOCH;

        assert_eq!(
            Minutes::between(start, start + Duration::seconds(47 * 60 + 59)),
            Minutes::new(47)
        );
        assert_eq!(
            Minutes::between(start + Duration::minutes(5), start),
            Minutes::ZERO
        );
    }

    #[test]
    fn minutes_read_as_hours_and_minutes() {
        assert_eq!(Minutes::new(45).to_string(), "45 min");
        assert_eq!(Minutes::new(120).to_string(), "2 h");
        assert_eq!(Minutes::new(135).to_string(), "2 h 15 min");
    }
}
