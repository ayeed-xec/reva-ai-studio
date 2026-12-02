use proptest::prelude::*;
use studio_booking::domain::lending::RECLAIM_NOTICE;
use studio_booking::domain::lifecycle::{
    BookingState, CHECK_IN_WINDOW, Ending, Event, IDLE_LIMIT, Rejected, Stage, next,
};
use studio_booking::domain::names::Minutes;
use studio_booking::domain::slot::TimeSlot;
use time::{Duration, OffsetDateTime};

const DIAGRAM: [(BookingState, BookingState); 8] = [
    (BookingState::Standby, BookingState::Confirmed),
    (BookingState::Standby, BookingState::Cancelled),
    (BookingState::Confirmed, BookingState::Active),
    (BookingState::Confirmed, BookingState::Released),
    (BookingState::Confirmed, BookingState::Cancelled),
    (BookingState::Active, BookingState::Active),
    (BookingState::Active, BookingState::Completed),
    (BookingState::Active, BookingState::Reclaimed),
];

fn minute(offset: i64) -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + Duration::days(20_000) + Duration::minutes(offset)
}

fn slots() -> impl Strategy<Value = TimeSlot> {
    (0_i64..600, 30_i64..=480).prop_filter_map("slots end after they start", |(start, length)| {
        TimeSlot::new(minute(start), minute(start + length)).ok()
    })
}

fn events() -> impl Strategy<Value = Event> {
    prop_oneof![
        slots().prop_map(Event::Offer),
        Just(Event::CheckIn),
        Just(Event::SessionStarted),
        Just(Event::Release),
        Just(Event::SlotEnded),
        Just(Event::CheckInMissed),
        Just(Event::Cancel),
        (0_i64..60).prop_map(|idle| Event::Reclaim {
            idle_for: Duration::minutes(idle)
        }),
    ]
}

fn histories() -> impl Strategy<Value = (TimeSlot, Vec<(i64, Event)>)> {
    (slots(), prop::collection::vec((0_i64..45, events()), 0..24))
}

fn replay(slot: TimeSlot, steps: &[(i64, Event)]) -> Vec<(Stage, Event, OffsetDateTime, Stage)> {
    let mut stage = Stage::Confirmed(slot);
    let mut now = slot.start() - Duration::minutes(30);
    let mut moves = Vec::new();
    for &(advance, event) in steps {
        now += Duration::minutes(advance);
        if let Ok(moved) = next(stage, event, now) {
            moves.push((stage, event, now, moved));
            stage = moved;
        }
    }
    moves
}

proptest! {
    #[test]
    fn every_transition_is_an_edge_of_the_lifecycle_diagram((slot, steps) in histories()) {
        for (from, _, _, to) in replay(slot, &steps) {
            prop_assert!(DIAGRAM.contains(&(from.state(), to.state())), "{from:?} -> {to:?}");
        }
    }

    #[test]
    fn an_ended_booking_accepts_no_further_event((slot, steps) in histories(), event in events(), late in 0_i64..2_000) {
        let ended = replay(slot, &steps)
            .into_iter()
            .map(|(_, _, _, to)| to)
            .filter(|stage| stage.state().is_ended());
        for stage in ended {
            prop_assert!(next(stage, event, minute(late)).is_err());
        }
    }

    #[test]
    fn a_held_booking_keeps_its_slot_and_holds_no_more_than_it((slot, steps) in histories()) {
        for (_, _, _, to) in replay(slot, &steps) {
            prop_assert_eq!(to.slot(), Some(slot));
            if let Some(ending) = to.ending() {
                prop_assert!(ending.held() <= slot.minutes());
                prop_assert!(ending.ended_at <= slot.end());
                let expected = ending
                    .started_at
                    .map_or(Minutes::ZERO, |started| Minutes::between(started, ending.ended_at));
                prop_assert_eq!(ending.held(), expected);
            }
        }
    }

    #[test]
    fn check_in_is_open_only_for_the_first_fifteen_minutes(slot in slots(), offset in -60_i64..120) {
        let now = slot.start() + Duration::minutes(offset);
        let open = now >= slot.start() && now < slot.start() + CHECK_IN_WINDOW;

        prop_assert_eq!(next(Stage::Confirmed(slot), Event::CheckIn, now).is_ok(), open);
    }

    #[test]
    fn a_missed_check_in_releases_the_slot_from_fifteen_minutes_on(slot in slots(), offset in -60_i64..120) {
        let now = slot.start() + Duration::minutes(offset);
        let released = next(Stage::Confirmed(slot), Event::CheckInMissed, now);

        if now >= slot.start() + CHECK_IN_WINDOW {
            prop_assert_eq!(released, Ok(Stage::Released(slot)));
        } else {
            prop_assert_eq!(released, Err(Rejected::NotDue { due: slot.start() + CHECK_IN_WINDOW }));
        }
    }

    #[test]
    fn only_twenty_idle_minutes_reclaim_a_session(slot in slots(), idle in 0_i64..60, into in 0_i64..30) {
        let checked_in = slot.start();
        let now = checked_in + Duration::minutes(into);
        let active = next(Stage::Confirmed(slot), Event::CheckIn, checked_in)
            .and_then(|stage| next(stage, Event::SessionStarted, checked_in));
        prop_assert!(active.is_ok());
        let reclaimed = active.and_then(|stage| next(stage, Event::Reclaim { idle_for: Duration::minutes(idle) }, now));

        prop_assert_eq!(reclaimed.is_ok(), Duration::minutes(idle) >= IDLE_LIMIT);
        if let Ok(stage) = reclaimed {
            prop_assert_eq!(stage.state(), BookingState::Reclaimed);
            prop_assert_eq!(stage.ending().map(Ending::held), Some(Minutes::between(checked_in, now.min(slot.end()))));
        }
    }
}

fn running(slot: TimeSlot) -> Result<Stage, Rejected> {
    next(Stage::Confirmed(slot), Event::CheckIn, slot.start())
        .and_then(|stage| next(stage, Event::SessionStarted, slot.start()))
}

proptest! {
    #[test]
    fn a_recalled_session_runs_five_minutes_past_the_notice_and_no_longer(slot in slots(), into in 0_i64..480) {
        let now = slot.start() + Duration::minutes(into);
        prop_assume!(now < slot.end());
        let recalled = running(slot).and_then(|stage| next(stage, Event::Recall, now));
        let stop = now + RECLAIM_NOTICE;

        let Ok(Stage::Active(held, session)) = recalled else {
            return Err(TestCaseError::fail(format!("{recalled:?}")));
        };
        prop_assert_eq!(held.start(), slot.start());
        prop_assert_eq!(held.end(), slot.end().min(stop));
        prop_assert_eq!(session.started_at, Some(slot.start()));
        if slot.end() > stop {
            prop_assert_eq!(held.end() - now, RECLAIM_NOTICE);
        }
    }

    #[test]
    fn a_recall_never_lengthens_or_repeats_a_booking(slot in slots(), into in 0_i64..480, later in 0_i64..60) {
        let now = slot.start() + Duration::minutes(into);
        prop_assume!(now < slot.end());
        let once = running(slot).and_then(|stage| next(stage, Event::Recall, now));
        let twice = once.and_then(|stage| next(stage, Event::Recall, now + Duration::minutes(later)));

        prop_assert!(twice.is_ok());
        let ends = |stage: Result<Stage, Rejected>| stage.ok().and_then(Stage::slot).map(TimeSlot::end);
        prop_assert!(ends(twice) <= ends(once));
        prop_assert!(ends(once) <= Some(slot.end()));
    }

    #[test]
    fn a_confirmed_booking_that_would_start_after_the_notice_is_cancelled_the_rest_are_shortened(slot in slots(), before in -120_i64..60) {
        let now = slot.start() + Duration::minutes(before);
        prop_assume!(now < slot.end());
        let recalled = next(Stage::Confirmed(slot), Event::Recall, now);

        if slot.start() >= now + RECLAIM_NOTICE {
            prop_assert_eq!(recalled, Ok(Stage::Cancelled(Some(slot))));
        } else {
            prop_assert_eq!(
                recalled.map(|stage| stage.slot().map(TimeSlot::end)),
                Ok(Some(slot.end().min(now + RECLAIM_NOTICE)))
            );
        }
    }

    #[test]
    fn an_ended_booking_cannot_be_recalled((slot, steps) in histories(), late in 0_i64..2_000) {
        let ended = replay(slot, &steps)
            .into_iter()
            .map(|(_, _, _, to)| to)
            .filter(|stage| stage.state().is_ended());
        for stage in ended {
            prop_assert!(next(stage, Event::Recall, minute(late)).is_err());
        }
    }
}

#[test]
fn a_slot_freed_by_a_no_show_is_offered_from_the_moment_it_is_released() -> Result<(), Rejected> {
    let slot = TimeSlot::new(minute(0), minute(120)).map_err(|_| Rejected::SlotOver)?;
    let released = next(Stage::Confirmed(slot), Event::CheckInMissed, minute(15))?;

    assert_eq!(
        released.frees_slot_early(minute(15)),
        TimeSlot::new(minute(15), minute(120)).ok()
    );
    assert_eq!(released.frees_slot_early(minute(100)), None);
    Ok(())
}

#[test]
fn hours_held_run_from_session_start_to_release() -> Result<(), Rejected> {
    let slot = TimeSlot::new(minute(0), minute(120)).map_err(|_| Rejected::SlotOver)?;
    let active = next(Stage::Confirmed(slot), Event::CheckIn, minute(3))?;
    let running = next(active, Event::SessionStarted, minute(3))?;
    let completed = next(running, Event::Release, minute(50))?;

    assert_eq!(completed.state(), BookingState::Completed);
    assert_eq!(completed.ending().map(Ending::held), Some(Minutes::new(47)));
    Ok(())
}

#[test]
fn a_session_that_never_started_holds_no_minutes() -> Result<(), Rejected> {
    let slot = TimeSlot::new(minute(0), minute(120)).map_err(|_| Rejected::SlotOver)?;
    let active = next(Stage::Confirmed(slot), Event::CheckIn, minute(1))?;
    let completed = next(active, Event::SlotEnded, minute(130))?;

    assert_eq!(completed.ending().map(Ending::held), Some(Minutes::ZERO));
    Ok(())
}
