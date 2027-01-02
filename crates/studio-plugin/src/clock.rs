use std::sync::{Mutex, MutexGuard, PoisonError};

use time::{Date, Duration, Month, OffsetDateTime, UtcOffset};

/// The studio's offset from UTC. India has no daylight saving time, so it never changes.
pub const STUDIO_OFFSET: UtcOffset = match UtcOffset::from_hms(5, 30, 0) {
    Ok(offset) => offset,
    Err(_) => UtcOffset::UTC,
};

/// Writes a day for a person to read, the way the web app does.
///
/// ```
/// use studio_plugin::day_text;
/// use time::{Date, Month};
///
/// # fn main() -> Result<(), time::error::ComponentRange> {
/// assert_eq!(
///     day_text(Date::from_calendar_date(2027, Month::January, 10)?),
///     "10 Jan 2027",
/// );
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn day_text(day: Date) -> String {
    let month = match day.month() {
        Month::January => "Jan",
        Month::February => "Feb",
        Month::March => "Mar",
        Month::April => "Apr",
        Month::May => "May",
        Month::June => "Jun",
        Month::July => "Jul",
        Month::August => "Aug",
        Month::September => "Sep",
        Month::October => "Oct",
        Month::November => "Nov",
        Month::December => "Dec",
    };
    format!("{} {month} {}", day.day(), day.year())
}

/// Writes the day of an instant in the studio's time zone for a person to read.
#[must_use]
pub fn studio_date(at: OffsetDateTime) -> String {
    day_text(at.to_offset(STUDIO_OFFSET).date())
}

/// Writes an instant in the studio's time zone for a person to read, the way the web app does.
///
/// ```
/// use studio_plugin::studio_date_time;
/// use time::OffsetDateTime;
///
/// # fn main() -> Result<(), time::error::ComponentRange> {
/// let due = OffsetDateTime::from_unix_timestamp(1_799_571_420)?;
///
/// assert_eq!(studio_date_time(due), "10 Jan 2027, 14:27");
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn studio_date_time(at: OffsetDateTime) -> String {
    let local = at.to_offset(STUDIO_OFFSET);
    format!(
        "{}, {:02}:{:02}",
        day_text(local.date()),
        local.hour(),
        local.minute()
    )
}

/// The source of the current time.
///
/// Domain rules take `now` as an argument; services and jobs read it from the clock in
/// [`PluginState`](crate::PluginState), so tests can move time without waiting.
///
/// ```
/// use studio_plugin::{Clock, SystemClock};
///
/// let clock: &dyn Clock = &SystemClock;
///
/// assert!(clock.now().year() >= 2026);
/// ```
pub trait Clock: Send + Sync + 'static {
    /// The current instant in UTC.
    fn now(&self) -> time::OffsetDateTime;
}

/// The wall clock, used by the running host.
///
/// ```
/// use studio_plugin::{Clock, SystemClock};
///
/// let earlier = SystemClock.now();
///
/// assert!(SystemClock.now() >= earlier);
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// A clock that moves only when a test moves it.
///
/// ```
/// use studio_plugin::{Clock, ManualClock};
/// use time::{Duration, OffsetDateTime};
///
/// let clock = ManualClock::starting_at(OffsetDateTime::UNIX_EPOCH);
/// clock.advance(Duration::minutes(15));
///
/// assert_eq!(clock.now(), OffsetDateTime::UNIX_EPOCH + Duration::minutes(15));
/// ```
#[derive(Debug)]
pub struct ManualClock {
    now: Mutex<OffsetDateTime>,
}

impl ManualClock {
    /// A clock that reads `start` until it is advanced.
    pub fn starting_at(start: OffsetDateTime) -> Self {
        Self {
            now: Mutex::new(start),
        }
    }

    /// Moves the clock forward by `by`.
    pub fn advance(&self, by: Duration) {
        let mut now = self.lock();
        *now = now.saturating_add(by);
    }

    fn lock(&self) -> MutexGuard<'_, OffsetDateTime> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Clock for ManualClock {
    fn now(&self) -> OffsetDateTime {
        *self.lock()
    }
}
