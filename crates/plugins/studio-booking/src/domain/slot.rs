use std::num::NonZeroU8;

use time::{Date, Duration, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use super::names::Minutes;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimeSlot {
    start: OffsetDateTime,
    end: OffsetDateTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a slot must end after it starts")]
pub struct EmptySlot;

impl TimeSlot {
    pub fn new(start: OffsetDateTime, end: OffsetDateTime) -> Result<Self, EmptySlot> {
        if end > start {
            Ok(Self { start, end })
        } else {
            Err(EmptySlot)
        }
    }

    pub fn start(self) -> OffsetDateTime {
        self.start
    }

    pub fn end(self) -> OffsetDateTime {
        self.end
    }

    pub fn minutes(self) -> Minutes {
        Minutes::between(self.start, self.end)
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.start < other.end && other.start < self.end
    }

    pub fn remainder_from(self, at: OffsetDateTime) -> Option<Self> {
        Self::new(at.max(self.start), self.end).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotGrid {
    offset: UtcOffset,
    opens_hour: u8,
    closes_hour: u8,
    length_hours: NonZeroU8,
    days_ahead: NonZeroU8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidGrid {
    #[error("slots must open before they close within one day; got {opens}:00 to {closes}:00")]
    Hours { opens: u8, closes: u8 },
    #[error("{length}-hour slots do not fit evenly between {opens}:00 and {closes}:00")]
    Uneven { length: u8, opens: u8, closes: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SlotRefusal {
    #[error("That time is not the start of a booking time. Pick a time from the list.")]
    OffGrid,
    #[error("That booking time has already started. Pick a later time.")]
    Started,
    #[error("You can book at most {days} days ahead. Pick an earlier day.")]
    TooFarAhead { days: u8 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub date: Date,
    pub slots: Vec<TimeSlot>,
}

impl SlotGrid {
    pub fn new(
        offset: UtcOffset,
        opens_hour: u8,
        closes_hour: u8,
        length_hours: NonZeroU8,
        days_ahead: NonZeroU8,
    ) -> Result<Self, InvalidGrid> {
        if opens_hour >= closes_hour || closes_hour > 24 {
            return Err(InvalidGrid::Hours {
                opens: opens_hour,
                closes: closes_hour,
            });
        }
        if (closes_hour - opens_hour) % length_hours != 0 {
            return Err(InvalidGrid::Uneven {
                length: length_hours.get(),
                opens: opens_hour,
                closes: closes_hour,
            });
        }
        Ok(Self {
            offset,
            opens_hour,
            closes_hour,
            length_hours,
            days_ahead,
        })
    }

    pub fn offset(&self) -> UtcOffset {
        self.offset
    }

    pub fn slot_minutes(&self) -> Minutes {
        Minutes::new(u32::from(self.length_hours.get()) * 60)
    }

    pub fn days(&self, now: OffsetDateTime) -> Vec<Day> {
        let today = now.to_offset(self.offset).date();
        (0..self.days_ahead.get())
            .filter_map(|ahead| today.checked_add(Duration::days(i64::from(ahead))))
            .map(|date| Day {
                date,
                slots: self.slots_on(date),
            })
            .collect()
    }

    pub fn bookable(
        &self,
        start: OffsetDateTime,
        now: OffsetDateTime,
    ) -> Result<TimeSlot, SlotRefusal> {
        let days = self.days(now);
        let horizon = days
            .iter()
            .flat_map(|day| &day.slots)
            .map(|slot| slot.end())
            .max();
        match days
            .iter()
            .flat_map(|day| &day.slots)
            .find(|slot| slot.start() == start)
        {
            _ if start <= now => Err(SlotRefusal::Started),
            Some(slot) => Ok(*slot),
            None if horizon.is_some_and(|horizon| start >= horizon) => {
                Err(SlotRefusal::TooFarAhead {
                    days: self.days_ahead.get(),
                })
            }
            None => Err(SlotRefusal::OffGrid),
        }
    }

    fn slots_on(self, date: Date) -> Vec<TimeSlot> {
        let length = Duration::hours(i64::from(self.length_hours.get()));
        (self.opens_hour..self.closes_hour)
            .step_by(usize::from(self.length_hours.get()))
            .filter_map(|hour| Time::from_hms(hour, 0, 0).ok())
            .map(|time| PrimitiveDateTime::new(date, time).assume_offset(self.offset))
            .filter_map(|start| TimeSlot::new(start, start.checked_add(length)?).ok())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use time::{Date, Duration, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

    use super::{InvalidGrid, SlotGrid, SlotRefusal, TimeSlot};

    fn india() -> UtcOffset {
        UtcOffset::from_hms(5, 30, 0).unwrap_or(UtcOffset::UTC)
    }

    fn at(day: u8, hour: u8, minute: u8) -> OffsetDateTime {
        let date = Date::from_calendar_date(2026, Month::December, day).unwrap_or(Date::MIN);
        let time = Time::from_hms(hour, minute, 0).unwrap_or(Time::MIDNIGHT);
        PrimitiveDateTime::new(date, time).assume_offset(india())
    }

    fn student_grid() -> Result<SlotGrid, InvalidGrid> {
        SlotGrid::new(
            india(),
            8,
            22,
            NonZeroU8::MIN.saturating_add(1),
            NonZeroU8::MIN.saturating_add(2),
        )
    }

    #[test]
    fn a_slot_cannot_end_before_it_starts() {
        let now = at(3, 9, 0);

        assert!(TimeSlot::new(now, now).is_err());
        assert!(TimeSlot::new(now, now - Duration::minutes(1)).is_err());
    }

    #[test]
    fn lists_two_hour_slots_from_eight_to_ten_at_night_for_three_days() -> Result<(), InvalidGrid> {
        let days = student_grid()?.days(at(3, 9, 10));

        assert_eq!(days.len(), 3);
        assert_eq!(days[0].slots.len(), 7);
        assert_eq!(days[0].slots[0].start(), at(3, 8, 0));
        assert_eq!(days[0].slots[6].end(), at(3, 22, 0));
        assert_eq!(days[2].slots[0].start(), at(5, 8, 0));
        Ok(())
    }

    #[test]
    fn books_only_future_slot_starts_inside_the_horizon() -> Result<(), InvalidGrid> {
        let grid = student_grid()?;
        let now = at(3, 9, 10);

        assert_eq!(
            grid.bookable(at(3, 10, 0), now).map(TimeSlot::start),
            Ok(at(3, 10, 0))
        );
        assert_eq!(grid.bookable(at(3, 8, 0), now), Err(SlotRefusal::Started));
        assert_eq!(grid.bookable(at(3, 10, 30), now), Err(SlotRefusal::OffGrid));
        assert_eq!(grid.bookable(at(3, 22, 0), now), Err(SlotRefusal::OffGrid));
        assert_eq!(
            grid.bookable(at(6, 8, 0), now),
            Err(SlotRefusal::TooFarAhead { days: 3 })
        );
        Ok(())
    }

    #[test]
    fn refuses_slots_that_do_not_divide_the_day() {
        let grid = SlotGrid::new(
            india(),
            8,
            21,
            NonZeroU8::MIN.saturating_add(1),
            NonZeroU8::MIN,
        );

        assert_eq!(
            grid,
            Err(InvalidGrid::Uneven {
                length: 2,
                opens: 8,
                closes: 21
            })
        );
    }

    #[test]
    fn the_remainder_of_a_slot_starts_no_earlier_than_the_slot() {
        let slot = TimeSlot::new(at(3, 10, 0), at(3, 12, 0));

        assert_eq!(
            slot.ok()
                .and_then(|slot| slot.remainder_from(at(3, 10, 20))),
            TimeSlot::new(at(3, 10, 20), at(3, 12, 0)).ok()
        );
        assert_eq!(
            slot.ok().and_then(|slot| slot.remainder_from(at(3, 12, 0))),
            None
        );
    }
}
