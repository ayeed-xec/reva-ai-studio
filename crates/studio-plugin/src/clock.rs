use std::sync::{Mutex, MutexGuard, PoisonError};

use time::{Duration, OffsetDateTime};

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
