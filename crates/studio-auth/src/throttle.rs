use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use time::{Duration, OffsetDateTime};

pub const FAILURES_BEFORE_LOCKOUT: u32 = 5;
pub const LOCKOUT: Duration = Duration::minutes(15);

#[derive(Clone, Default)]
pub struct SignInThrottle {
    failures: Arc<Mutex<HashMap<String, Failures>>>,
}

#[derive(Clone, Copy)]
struct Failures {
    count: u32,
    last: OffsetDateTime,
}

impl SignInThrottle {
    #[must_use]
    pub fn is_locked(&self, username: &str, now: OffsetDateTime) -> bool {
        self.failures().get(username).is_some_and(|failures| {
            failures.count >= FAILURES_BEFORE_LOCKOUT && failures.last.saturating_add(LOCKOUT) > now
        })
    }

    pub fn record_failure(&self, username: &str, now: OffsetDateTime) {
        let mut failures = self.failures();
        failures.retain(|_, failures| failures.last.saturating_add(LOCKOUT) > now);
        let entry = failures.entry(username.to_owned()).or_insert(Failures {
            count: 0,
            last: now,
        });
        entry.count = entry.count.saturating_add(1);
        entry.last = now;
    }

    pub fn record_success(&self, username: &str) {
        self.failures().remove(username);
    }

    fn failures(&self) -> MutexGuard<'_, HashMap<String, Failures>> {
        self.failures.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USERNAME: &str = "fixture.student";

    fn start() -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH
    }

    fn fail(throttle: &SignInThrottle, times: u32, at: OffsetDateTime) {
        for _ in 0..times {
            throttle.record_failure(USERNAME, at);
        }
    }

    #[test]
    fn allows_four_wrong_passwords() {
        let throttle = SignInThrottle::default();
        fail(&throttle, FAILURES_BEFORE_LOCKOUT - 1, start());

        assert!(!throttle.is_locked(USERNAME, start()));
    }

    #[test]
    fn locks_the_username_after_five_wrong_passwords() {
        let throttle = SignInThrottle::default();
        fail(&throttle, FAILURES_BEFORE_LOCKOUT, start());

        assert!(throttle.is_locked(USERNAME, start() + Duration::minutes(14)));
        assert!(!throttle.is_locked("fixture.faculty", start()));
    }

    #[test]
    fn unlocks_fifteen_minutes_after_the_last_wrong_password() {
        let throttle = SignInThrottle::default();
        fail(&throttle, FAILURES_BEFORE_LOCKOUT, start());

        assert!(!throttle.is_locked(USERNAME, start() + LOCKOUT));
    }

    #[test]
    fn counts_again_from_one_after_a_lockout_ends() {
        let throttle = SignInThrottle::default();
        fail(&throttle, FAILURES_BEFORE_LOCKOUT, start());
        fail(&throttle, 1, start() + LOCKOUT);

        assert!(!throttle.is_locked(USERNAME, start() + LOCKOUT));
    }

    #[test]
    fn a_right_password_clears_the_count() {
        let throttle = SignInThrottle::default();
        fail(&throttle, FAILURES_BEFORE_LOCKOUT - 1, start());
        throttle.record_success(USERNAME);
        fail(&throttle, 1, start());

        assert!(!throttle.is_locked(USERNAME, start()));
    }
}
