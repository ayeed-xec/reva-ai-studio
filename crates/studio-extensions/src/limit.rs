use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use uuid::Uuid;

const CALLS_PER_MINUTE: u32 = 600;

#[derive(Default)]
pub struct RateLimit {
    windows: Mutex<HashMap<Uuid, (i64, u32)>>,
}

impl RateLimit {
    pub fn admit(&self, installation: Uuid, now: i64) -> Result<(), i64> {
        let minute = now.div_euclid(60);
        let mut windows = self.windows.lock().unwrap_or_else(PoisonError::into_inner);
        let window = windows.entry(installation).or_insert((minute, 0));
        if window.0 != minute {
            *window = (minute, 0);
        }
        if window.1 >= CALLS_PER_MINUTE {
            return Err(60 - now.rem_euclid(60));
        }
        window.1 += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{CALLS_PER_MINUTE, RateLimit};

    #[test]
    fn refuses_calls_past_the_limit_until_the_next_minute() {
        let limit = RateLimit::default();
        let installation = Uuid::now_v7();
        for _ in 0..CALLS_PER_MINUTE {
            assert_eq!(limit.admit(installation, 6_000), Ok(()));
        }

        assert_eq!(limit.admit(installation, 6_045), Err(15));
        assert_eq!(limit.admit(Uuid::now_v7(), 6_045), Ok(()));
        assert_eq!(limit.admit(installation, 6_060), Ok(()));
    }
}
