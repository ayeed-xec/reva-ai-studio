use time::{Duration, OffsetDateTime, Time, UtcOffset};

use crate::run::RunId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Waiting {
    pub(crate) run: RunId,
    pub(crate) queued_at: OffsetDateTime,
    pub(crate) in_lab_window: bool,
    pub(crate) need_mib: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SliceLoad {
    pub(crate) slice: u16,
    pub(crate) reserved_mib: u32,
    pub(crate) runs: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Room {
    pub(crate) budget_mib: u32,
    pub(crate) runs_per_slice: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) run: RunId,
    pub(crate) slice: u16,
}

pub(crate) fn queue_order(waiting: &mut [Waiting]) {
    waiting.sort_by_key(|run| (!run.in_lab_window, run.queued_at, run.run.as_uuid()));
}

pub(crate) fn fits_empty_slice(need_mib: u32, room: Room) -> bool {
    need_mib <= room.budget_mib
}

pub(crate) fn place(need_mib: u32, loads: &[SliceLoad], room: Room) -> Option<u16> {
    loads
        .iter()
        .filter(|load| load.runs < room.runs_per_slice)
        .filter_map(|load| {
            let left = room.budget_mib.checked_sub(load.reserved_mib)?;
            left.checked_sub(need_mib).map(|spare| (spare, load.slice))
        })
        .min()
        .map(|(_, slice)| slice)
}

pub(crate) fn admit_in_order(
    ordered: &[Waiting],
    loads: &mut [SliceLoad],
    room: Room,
) -> Vec<Placement> {
    let mut placements = Vec::new();
    for waiting in ordered {
        let Some(slice) = place(waiting.need_mib, loads, room) else {
            break;
        };
        if let Some(load) = loads.iter_mut().find(|load| load.slice == slice) {
            load.reserved_mib = load.reserved_mib.saturating_add(waiting.need_mib);
            load.runs = load.runs.saturating_add(1);
        }
        placements.push(Placement {
            run: waiting.run,
            slice,
        });
    }
    placements
}

pub(crate) fn day_around(
    now: OffsetDateTime,
    offset: UtcOffset,
) -> (OffsetDateTime, OffsetDateTime) {
    let local = now.to_offset(offset);
    let start = local.replace_time(Time::MIDNIGHT);
    (start, start + Duration::DAY)
}

pub(crate) fn minutes_used(
    spans: &[(OffsetDateTime, Option<OffsetDateTime>)],
    day: (OffsetDateTime, OffsetDateTime),
    now: OffsetDateTime,
) -> u32 {
    let (day_start, day_end) = day;
    let seconds: i64 = spans
        .iter()
        .map(|&(started, finished)| {
            let from = started.max(day_start);
            let until = finished.unwrap_or(now).min(day_end).min(now);
            (until - from).whole_seconds().max(0)
        })
        .sum();
    u32::try_from(seconds.div_euclid(60)).unwrap_or(u32::MAX)
}

pub(crate) fn time_limit(run_minutes: u32, daily_minutes: u32, used: u32) -> u32 {
    run_minutes.min(daily_minutes.saturating_sub(used)).max(1)
}

pub(crate) fn expected_start(
    ahead: usize,
    mut live_ends: Vec<OffsetDateTime>,
    run_minutes: u32,
    now: OffsetDateTime,
) -> OffsetDateTime {
    live_ends.sort();
    let Some(count) = std::num::NonZeroUsize::new(live_ends.len()) else {
        return now;
    };
    let round = u32::try_from(ahead / count).unwrap_or(u32::MAX);
    let earliest = live_ends
        .get(ahead % count)
        .copied()
        .unwrap_or(now)
        .max(now);
    earliest + Duration::minutes(i64::from(run_minutes.saturating_mul(round)))
}

#[cfg(test)]
mod tests {
    use time::{Date, Duration, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

    use super::{
        Placement, Room, SliceLoad, Waiting, admit_in_order, day_around, expected_start,
        fits_empty_slice, minutes_used, place, queue_order, time_limit,
    };
    use crate::run::RunId;

    const NINE: OffsetDateTime = at(3, 9, 0);
    const ROOM: Room = Room {
        budget_mib: 22_528,
        runs_per_slice: 4,
    };

    const fn india() -> UtcOffset {
        match UtcOffset::from_hms(5, 30, 0) {
            Ok(offset) => offset,
            Err(_) => UtcOffset::UTC,
        }
    }

    const fn at(day: u8, hour: u8, minute: u8) -> OffsetDateTime {
        let date = match Date::from_calendar_date(2026, Month::December, day) {
            Ok(date) => date,
            Err(_) => Date::MIN,
        };
        let time = match Time::from_hms(hour, minute, 0) {
            Ok(time) => time,
            Err(_) => Time::MIDNIGHT,
        };
        PrimitiveDateTime::new(date, time).assume_offset(india())
    }

    fn run(minute: i64, in_lab_window: bool, need_mib: u32) -> Waiting {
        Waiting {
            run: RunId::generate(),
            queued_at: NINE + Duration::minutes(minute),
            in_lab_window,
            need_mib,
        }
    }

    fn empty(slices: u16) -> Vec<SliceLoad> {
        (0..slices)
            .map(|slice| SliceLoad {
                slice,
                reserved_mib: 0,
                runs: 0,
            })
            .collect()
    }

    #[test]
    fn the_oldest_waiting_run_goes_first() {
        let (late, early, middle) = (run(9, false, 1), run(1, false, 1), run(5, false, 1));
        let mut queue = [late, early, middle];

        queue_order(&mut queue);

        assert_eq!(queue, [early, middle, late]);
    }

    #[test]
    fn runs_from_a_batch_in_its_lab_window_go_before_older_runs() {
        let (old, class, older_class) = (run(1, false, 1), run(8, true, 1), run(4, true, 1));
        let mut queue = [old, class, older_class];

        queue_order(&mut queue);

        assert_eq!(queue, [older_class, class, old]);
    }

    #[test]
    fn a_run_goes_to_the_fullest_slice_it_still_fits() {
        let loads = [
            SliceLoad {
                slice: 0,
                reserved_mib: 4_000,
                runs: 1,
            },
            SliceLoad {
                slice: 1,
                reserved_mib: 15_000,
                runs: 2,
            },
            SliceLoad {
                slice: 2,
                reserved_mib: 20_000,
                runs: 3,
            },
        ];

        assert_eq!(place(5_000, &loads, ROOM), Some(1));
        assert_eq!(place(2_000, &loads, ROOM), Some(2));
    }

    #[test]
    fn a_slice_takes_no_more_runs_than_its_cap_even_with_memory_left() {
        let loads = [SliceLoad {
            slice: 0,
            reserved_mib: 4_000,
            runs: 4,
        }];

        assert_eq!(place(1_000, &loads, ROOM), None);
    }

    #[test]
    fn packing_fills_each_slice_up_to_its_budget() {
        let queue: Vec<Waiting> = (0..10).map(|minute| run(minute, false, 4_700)).collect();
        let mut loads = empty(2);

        let placed = admit_in_order(&queue, &mut loads, ROOM);

        assert_eq!(placed.len(), 8);
        assert!(
            loads
                .iter()
                .all(|load| load.runs == 4 && load.reserved_mib <= 22_528)
        );
    }

    #[test]
    fn packing_stops_at_the_first_run_that_does_not_fit_so_it_keeps_its_turn() {
        let big = run(1, false, 12_000);
        let small = run(2, false, 3_000);
        let mut loads = [SliceLoad {
            slice: 0,
            reserved_mib: 15_000,
            runs: 2,
        }];

        let placed = admit_in_order(&[big, small], &mut loads, ROOM);

        assert_eq!(placed, Vec::<Placement>::new());
    }

    #[test]
    fn a_run_larger_than_the_budget_fits_no_slice_even_when_all_are_empty() {
        assert!(!fits_empty_slice(23_000, ROOM));
        assert_eq!(place(23_000, &empty(4), ROOM), None);
        assert!(fits_empty_slice(22_528, ROOM));
    }

    #[test]
    fn minutes_used_today_count_only_time_inside_the_local_day() {
        let now = at(3, 10, 0);
        let day = day_around(now, india());
        let spans = [
            (at(2, 23, 50), Some(at(3, 0, 20))),
            (at(3, 8, 0), Some(at(3, 8, 30))),
            (at(3, 9, 45), None),
        ];

        assert_eq!(day.0, at(3, 0, 0));
        assert_eq!(minutes_used(&spans, day, now), 20 + 30 + 15);
    }

    #[test]
    fn a_run_may_last_only_as_long_as_the_minutes_left_today() {
        assert_eq!(time_limit(30, 90, 0), 30);
        assert_eq!(time_limit(30, 90, 75), 15);
        assert_eq!(time_limit(30, 90, 90), 1);
    }

    #[test]
    fn a_waiting_run_starts_roughly_when_enough_live_runs_end() {
        let ends = vec![NINE + Duration::minutes(20), NINE + Duration::minutes(10)];

        assert_eq!(
            expected_start(0, ends.clone(), 30, NINE),
            NINE + Duration::minutes(10)
        );
        assert_eq!(
            expected_start(1, ends.clone(), 30, NINE),
            NINE + Duration::minutes(20)
        );
        assert_eq!(
            expected_start(2, ends, 30, NINE),
            NINE + Duration::minutes(40)
        );
        assert_eq!(expected_start(3, Vec::new(), 30, NINE), NINE);
    }

    #[test]
    fn ids_break_ties_between_runs_queued_at_the_same_moment() {
        let Some(id) = RunId::parse("00000000-0000-7000-8000-000000000001") else {
            panic!("the first id does not parse");
        };
        let Some(later) = RunId::parse("00000000-0000-7000-8000-000000000002") else {
            panic!("the second id does not parse");
        };
        let first = Waiting {
            run: id,
            ..run(0, false, 1)
        };
        let second = Waiting {
            run: later,
            ..first
        };
        let mut queue = [second, first];

        queue_order(&mut queue);

        assert_eq!(queue, [first, second]);
    }
}
