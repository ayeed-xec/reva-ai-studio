use studio_ports::metrics::Point;
use time::{Duration, OffsetDateTime};

pub const IDLE_BELOW_PERCENT: f64 = 5.0;
pub const READING_FRESH_FOR: Duration = Duration::minutes(3);
pub const LOOK_BACK: Duration = Duration::minutes(25);

pub fn idle_for(
    utilisation: &[Point],
    session_started: OffsetDateTime,
    now: OffsetDateTime,
) -> Duration {
    let Some(latest) = utilisation.last() else {
        return Duration::ZERO;
    };
    if now - latest.at > READING_FRESH_FOR {
        return Duration::ZERO;
    }
    utilisation
        .iter()
        .rev()
        .take_while(|point| point.value < IDLE_BELOW_PERCENT && point.at >= session_started)
        .last()
        .map_or(Duration::ZERO, |first_idle| now - first_idle.at)
}

#[cfg(test)]
mod tests {
    use studio_ports::metrics::Point;
    use time::{Duration, OffsetDateTime};

    use super::idle_for;

    fn minute(offset: i64) -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH + Duration::minutes(offset)
    }

    fn series(values: &[(i64, f64)]) -> Vec<Point> {
        values
            .iter()
            .map(|&(at, value)| Point {
                at: minute(at),
                value,
            })
            .collect()
    }

    #[test]
    fn counts_idleness_back_to_the_first_quiet_reading_after_the_last_busy_one() {
        let points = series(&[(0, 90.0), (5, 2.0), (10, 0.0), (25, 1.0)]);

        assert_eq!(
            idle_for(&points, minute(0), minute(25)),
            Duration::minutes(20)
        );
    }

    #[test]
    fn a_busy_latest_reading_means_not_idle() {
        let points = series(&[(0, 1.0), (24, 1.0), (25, 60.0)]);

        assert_eq!(idle_for(&points, minute(0), minute(25)), Duration::ZERO);
    }

    #[test]
    fn missing_or_stale_readings_never_count_as_idle() {
        let stale = series(&[(0, 0.0), (10, 0.0)]);

        assert_eq!(idle_for(&[], minute(0), minute(30)), Duration::ZERO);
        assert_eq!(idle_for(&stale, minute(0), minute(30)), Duration::ZERO);
    }

    #[test]
    fn idleness_before_the_session_started_does_not_count() {
        let points = series(&[(0, 0.0), (10, 0.0), (20, 0.0), (30, 0.0)]);

        assert_eq!(
            idle_for(&points, minute(18), minute(30)),
            Duration::minutes(10)
        );
    }
}
