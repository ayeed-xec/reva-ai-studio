use std::time::Duration;

use serde::{Deserialize, Serialize};
use studio_ports::metrics::{Point, RangeQuery};
use time::OffsetDateTime;

const GAP_TOLERANCE_NUMERATOR: i64 = 3;
const GAP_TOLERANCE_DENOMINATOR: i64 = 2;

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub(crate) enum Range {
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "6h")]
    SixHours,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
}

pub(crate) type Sample = (i64, Option<f64>);

impl Range {
    pub(crate) fn window(self) -> Duration {
        Duration::from_secs(match self {
            Self::Hour => 3_600,
            Self::SixHours => 6 * 3_600,
            Self::Day => 24 * 3_600,
            Self::Week => 7 * 24 * 3_600,
        })
    }

    pub(crate) fn step(self) -> Duration {
        Duration::from_secs(match self {
            Self::Hour => 15,
            Self::SixHours => 90,
            Self::Day => 300,
            Self::Week => 2_400,
        })
    }

    pub(crate) fn query(self, end: OffsetDateTime) -> Option<RangeQuery> {
        RangeQuery::new(end - self.window(), end, self.step()).ok()
    }
}

pub(crate) fn with_gaps(points: &[Point], step: Duration) -> Vec<Sample> {
    let step = i64::try_from(step.as_secs()).unwrap_or(i64::MAX);
    let limit = step.saturating_mul(GAP_TOLERANCE_NUMERATOR) / GAP_TOLERANCE_DENOMINATOR;
    let mut samples = Vec::with_capacity(points.len());
    let mut previous: Option<i64> = None;
    for point in points {
        let at = point.at.unix_timestamp();
        let gap = previous.filter(|before| at - before > limit);
        if let Some(before) = gap {
            samples.push((before + step, None));
        }
        samples.push((at, Some(point.value)));
        previous = Some(at);
    }
    samples
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(seconds: i64, value: f64) -> Point {
        Point {
            at: OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(seconds),
            value,
        }
    }

    #[test]
    fn every_range_stays_within_about_three_hundred_points() {
        for range in [Range::Hour, Range::SixHours, Range::Day, Range::Week] {
            let points = range.window().as_secs() / range.step().as_secs();
            assert!((100..=300).contains(&points), "{range:?}: {points}");
        }
    }

    #[test]
    fn a_missing_stretch_becomes_one_null_sample_not_zeros() {
        let points = [point(0, 1.0), point(15, 2.0), point(120, 3.0)];

        let samples = with_gaps(&points, Duration::from_secs(15));

        assert_eq!(
            samples,
            vec![
                (0, Some(1.0)),
                (15, Some(2.0)),
                (30, None),
                (120, Some(3.0))
            ]
        );
    }
}
