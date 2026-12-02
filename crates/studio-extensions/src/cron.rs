use time::{Duration, OffsetDateTime, UtcOffset};

const LOOKBACK_MINUTES: u32 = 366 * 24 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cron {
    minutes: u64,
    hours: u64,
    days: u64,
    months: u64,
    weekdays: u64,
    any_day: bool,
    any_weekday: bool,
}

impl Cron {
    pub fn parse(text: &str) -> Option<Self> {
        let fields: Vec<&str> = text.split(' ').collect();
        let [minute, hour, day, month, weekday] = fields.as_slice() else {
            return None;
        };
        let weekdays = field(weekday, 0, 7)?;
        Some(Self {
            minutes: field(minute, 0, 59)?,
            hours: field(hour, 0, 23)?,
            days: field(day, 1, 31)?,
            months: field(month, 1, 12)?,
            weekdays: if weekdays & (1 << 7) == 0 {
                weekdays
            } else {
                weekdays | 1
            },
            any_day: *day == "*",
            any_weekday: *weekday == "*",
        })
    }

    pub fn matches(&self, at: OffsetDateTime) -> bool {
        let day = has(self.days, at.day());
        let weekday = has(self.weekdays, at.weekday().number_days_from_sunday());
        let day_matches = match (self.any_day, self.any_weekday) {
            (false, false) => day || weekday,
            _ => day && weekday,
        };
        has(self.minutes, at.minute())
            && has(self.hours, at.hour())
            && has(self.months, u8::from(at.month()))
            && day_matches
    }

    pub fn latest_due(
        &self,
        after: OffsetDateTime,
        now: OffsetDateTime,
        offset: UtcOffset,
    ) -> Option<OffsetDateTime> {
        let mut candidate = now.replace_second(0).ok()?.replace_nanosecond(0).ok()?;
        for _ in 0..LOOKBACK_MINUTES {
            if candidate <= after {
                return None;
            }
            if self.matches(candidate.to_offset(offset)) {
                return Some(candidate);
            }
            candidate = candidate.checked_sub(Duration::MINUTE)?;
        }
        None
    }
}

fn has(set: u64, value: u8) -> bool {
    set.checked_shr(u32::from(value))
        .is_some_and(|bits| bits & 1 == 1)
}

fn field(text: &str, least: u8, most: u8) -> Option<u64> {
    text.split(',').try_fold(0_u64, |set, item| {
        let (range, step) = match item.split_once('/') {
            Some((range, step)) => (range, step.parse::<u8>().ok().filter(|step| *step > 0)?),
            None => (item, 1),
        };
        let (start, end) = match range {
            "*" => (least, most),
            _ => match range.split_once('-') {
                Some((from, to)) => (number(from, least, most)?, number(to, least, most)?),
                None if item.contains('/') => (number(range, least, most)?, most),
                None => {
                    let only = number(range, least, most)?;
                    (only, only)
                }
            },
        };
        if start > end {
            return None;
        }
        Some(
            (start..=end)
                .step_by(usize::from(step))
                .fold(set, |set, value| set | (1_u64 << value)),
        )
    })
}

fn number(text: &str, least: u8, most: u8) -> Option<u8> {
    text.parse::<u8>()
        .ok()
        .filter(|value| (least..=most).contains(value))
}

#[cfg(test)]
mod tests {
    use time::{Date, Duration, Month, OffsetDateTime, UtcOffset};

    use super::Cron;

    type TestResult = Result<(), time::error::ComponentRange>;

    fn december(
        day: u8,
        hour: u8,
        minute: u8,
    ) -> Result<OffsetDateTime, time::error::ComponentRange> {
        Ok(Date::from_calendar_date(2026, Month::December, day)?
            .with_hms(hour, minute, 0)?
            .assume_utc())
    }

    #[test]
    fn reads_steps_ranges_lists_and_sunday_as_seven() -> TestResult {
        let every_quarter = Cron::parse("*/15 9-17 * * 1-5");
        let weekend = Cron::parse("0 7 * * 6,7");
        let monday = december(7, 9, 45)?;
        let sunday = december(6, 9, 45)?;

        assert!(every_quarter.is_some_and(|cron| cron.matches(monday)));
        assert!(every_quarter.is_some_and(|cron| !cron.matches(sunday)));
        let sunday_morning = december(6, 7, 0)?;
        assert!(weekend.is_some_and(|cron| cron.matches(sunday_morning)));
        assert_eq!(Cron::parse("60 * * * *"), None);
        assert_eq!(Cron::parse("* * * *"), None);
        assert_eq!(Cron::parse("5-1 * * * *"), None);
        Ok(())
    }

    #[test]
    fn finds_only_the_latest_missed_run_in_the_host_time_zone() -> TestResult {
        let daily = Cron::parse("0 7 * * *");
        let india = UtcOffset::from_hms(5, 30, 0)?;
        let now = december(7, 3, 0)?;
        let seven_in_india = december(7, 1, 30)?;

        let due = daily.and_then(|cron| cron.latest_due(now - Duration::days(3), now, india));
        let again = daily.and_then(|cron| cron.latest_due(seven_in_india, now, india));

        assert_eq!(due, Some(seven_in_india));
        assert_eq!(again, None);
        Ok(())
    }
}
