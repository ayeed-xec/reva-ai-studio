pub mod store;

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::contract::TurnState;
use crate::settings::PlannerSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    pub notice: Duration,
    pub missed_after: Duration,
    pub hold: Duration,
}

impl Timing {
    pub fn of(settings: &PlannerSettings) -> Self {
        Self {
            notice: minutes(settings.gpu_notice_minutes),
            missed_after: minutes(settings.missed_turn_minutes),
            hold: minutes(settings.disconnect_hold_minutes),
        }
    }
}

fn minutes(value: u32) -> Duration {
    Duration::minutes(i64::from(value))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnFacts {
    pub state: TurnState,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
    pub joined_at: Option<OffsetDateTime>,
    pub last_seen_at: Option<OffsetDateTime>,
    pub lab_ends_at: OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Notify,
    Activate,
    Miss,
    Leave,
    Finish,
}

impl Step {
    pub fn becomes(self) -> TurnState {
        match self {
            Self::Notify => TurnState::Notified,
            Self::Activate => TurnState::Active,
            Self::Miss => TurnState::Missed,
            Self::Leave => TurnState::Released,
            Self::Finish => TurnState::Finished,
        }
    }

    pub fn frees_seat(self) -> bool {
        matches!(self, Self::Miss | Self::Leave)
    }

    pub fn event(self) -> Option<&'static str> {
        match self {
            Self::Miss => Some("missed"),
            Self::Leave => Some("left"),
            _ => None,
        }
    }
}

pub fn step(turn: &TurnFacts, now: OffsetDateTime, timing: Timing) -> Option<Step> {
    let ends = turn.ends_at.min(turn.lab_ends_at);
    if !turn.state.holds_seat() {
        return None;
    }
    if now >= ends {
        return Some(Step::Finish);
    }
    match turn.state {
        TurnState::Planned | TurnState::Notified if now >= turn.starts_at => Some(Step::Activate),
        TurnState::Planned if now >= turn.starts_at - timing.notice => Some(Step::Notify),
        TurnState::Active => match (turn.joined_at, turn.last_seen_at) {
            (None, _) if now >= turn.starts_at + timing.missed_after => Some(Step::Miss),
            (Some(_), Some(seen)) if now > seen + timing.hold => Some(Step::Leave),
            _ => None,
        },
        _ => None,
    }
}

pub fn advance(turn: &TurnFacts, now: OffsetDateTime, timing: Timing) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut current = turn.clone();
    while let Some(next) = step(&current, now, timing) {
        steps.push(next);
        current.state = next.becomes();
    }
    steps
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreedSeat {
    pub reservation: Uuid,
    pub ends_at: OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiter {
    pub reservation: Uuid,
    pub user: Uuid,
    pub since: OffsetDateTime,
}

pub fn reassign(
    freed: &[FreedSeat],
    waiting: &[Waiter],
    now: OffsetDateTime,
) -> Vec<(usize, Uuid)> {
    let mut queue: Vec<&Waiter> = waiting.iter().collect();
    queue.sort_by_key(|waiter| (waiter.since, waiter.user));
    let mut seated = HashSet::new();
    let mut given = Vec::new();
    for (index, seat) in freed.iter().enumerate() {
        if seat.ends_at <= now {
            continue;
        }
        if let Some(waiter) = queue
            .iter()
            .find(|waiter| waiter.reservation == seat.reservation && !seated.contains(&waiter.user))
        {
            seated.insert(waiter.user);
            given.push((index, waiter.user));
        }
    }
    given
}

pub fn may_start_gpu(
    active_turn: bool,
    now: OffsetDateTime,
    lab_ends_at: Option<OffsetDateTime>,
) -> bool {
    active_turn && lab_ends_at.is_some_and(|ends| now < ends)
}

pub fn editable_on_cpu(
    now: OffsetDateTime,
    lab_ends_at: Option<OffsetDateTime>,
    due_at: Option<OffsetDateTime>,
    editable_until_due: bool,
) -> bool {
    match (lab_ends_at, due_at) {
        (Some(ends), _) if now < ends => true,
        (_, Some(due)) if editable_until_due => now < due,
        (Some(_), _) => false,
        (None, Some(due)) => now < due,
        (None, None) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minute: i64) -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH + Duration::hours(500_000) + Duration::minutes(minute)
    }

    fn timing() -> Timing {
        Timing::of(&PlannerSettings::default())
    }

    fn turn(state: TurnState) -> TurnFacts {
        TurnFacts {
            state,
            starts_at: at(0),
            ends_at: at(30),
            joined_at: None,
            last_seen_at: None,
            lab_ends_at: at(120),
        }
    }

    #[test]
    fn a_planned_turn_is_noticed_five_minutes_before_and_activates_on_time() {
        let planned = turn(TurnState::Planned);
        assert_eq!(step(&planned, at(-6), timing()), None);
        assert_eq!(step(&planned, at(-5), timing()), Some(Step::Notify));
        assert_eq!(step(&turn(TurnState::Notified), at(-1), timing()), None);
        assert_eq!(
            step(&turn(TurnState::Notified), at(0), timing()),
            Some(Step::Activate)
        );
        assert_eq!(advance(&planned, at(1), timing()), [Step::Activate]);
    }

    #[test]
    fn an_unjoined_seat_is_missed_after_five_minutes() {
        let active = turn(TurnState::Active);
        assert_eq!(step(&active, at(4), timing()), None);
        assert_eq!(step(&active, at(5), timing()), Some(Step::Miss));
        let joined = TurnFacts {
            joined_at: Some(at(1)),
            last_seen_at: Some(at(4)),
            ..active
        };
        assert_eq!(step(&joined, at(6), timing()), None);
    }

    #[test]
    fn a_disconnected_student_keeps_the_seat_for_the_hold_then_leaves() {
        let seen = TurnFacts {
            joined_at: Some(at(1)),
            last_seen_at: Some(at(10)),
            ..turn(TurnState::Active)
        };
        assert_eq!(step(&seen, at(15), timing()), None);
        assert_eq!(step(&seen, at(16), timing()), Some(Step::Leave));
    }

    #[test]
    fn gpu_access_ends_with_the_turn_and_with_the_lab() {
        assert_eq!(
            step(&turn(TurnState::Active), at(30), timing()),
            Some(Step::Finish)
        );
        let short_lab = TurnFacts {
            lab_ends_at: at(10),
            joined_at: Some(at(1)),
            last_seen_at: Some(at(9)),
            ..turn(TurnState::Active)
        };
        assert_eq!(step(&short_lab, at(10), timing()), Some(Step::Finish));
        assert_eq!(
            advance(&turn(TurnState::Planned), at(40), timing()),
            [Step::Finish]
        );
        for done in [
            TurnState::Finished,
            TurnState::Released,
            TurnState::Missed,
            TurnState::Cancelled,
        ] {
            assert_eq!(step(&turn(done), at(40), timing()), None);
        }
    }

    #[test]
    fn freed_seats_go_to_the_longest_waiting_student_of_the_same_lab_once() {
        let (lab, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let (first, second, elsewhere) = (
            Uuid::from_u128(10),
            Uuid::from_u128(11),
            Uuid::from_u128(12),
        );
        let waiting = [
            Waiter {
                reservation: lab,
                user: second,
                since: at(3),
            },
            Waiter {
                reservation: other,
                user: elsewhere,
                since: at(0),
            },
            Waiter {
                reservation: lab,
                user: first,
                since: at(1),
            },
        ];
        let freed = [
            FreedSeat {
                reservation: lab,
                ends_at: at(30),
            },
            FreedSeat {
                reservation: lab,
                ends_at: at(30),
            },
            FreedSeat {
                reservation: lab,
                ends_at: at(30),
            },
            FreedSeat {
                reservation: lab,
                ends_at: at(4),
            },
        ];
        assert_eq!(reassign(&freed, &waiting, at(5)), [(0, first), (1, second)]);
    }

    #[test]
    fn no_seat_no_gpu_and_cpu_editing_until_the_due_date() {
        assert!(!may_start_gpu(false, at(0), Some(at(60))));
        assert!(!may_start_gpu(true, at(60), Some(at(60))));
        assert!(may_start_gpu(true, at(0), Some(at(60))));
        assert!(editable_on_cpu(at(70), Some(at(60)), Some(at(100)), true));
        assert!(!editable_on_cpu(at(70), Some(at(60)), Some(at(100)), false));
        assert!(!editable_on_cpu(at(100), Some(at(60)), Some(at(100)), true));
        assert!(editable_on_cpu(at(10), Some(at(60)), Some(at(5)), false));
    }

    mod properties {
        use super::*;
        use proptest::prelude::*;

        fn state() -> impl Strategy<Value = TurnState> {
            prop_oneof![
                Just(TurnState::Planned),
                Just(TurnState::Notified),
                Just(TurnState::Active),
                Just(TurnState::Finished),
                Just(TurnState::Released),
                Just(TurnState::Missed),
                Just(TurnState::Cancelled),
            ]
        }

        proptest! {
            #[test]
            fn advancing_ends_in_a_resting_state_and_never_holds_a_seat_after_the_lab(
                state in state(),
                start in -60i64..60,
                length in 1i64..90,
                lab_end in 1i64..200,
                joined in proptest::option::of(0i64..60),
                seen in proptest::option::of(0i64..90),
                now in -60i64..240,
            ) {
                let facts = TurnFacts {
                    state,
                    starts_at: at(start),
                    ends_at: at(start + length),
                    joined_at: joined.map(at),
                    last_seen_at: seen.map(at),
                    lab_ends_at: at(lab_end),
                };
                let steps = advance(&facts, at(now), timing());
                prop_assert!(steps.len() <= 3);
                let last = steps.last().map_or(state, |step| step.becomes());
                let rested = TurnFacts { state: last, ..facts.clone() };
                prop_assert_eq!(step(&rested, at(now), timing()), None);
                if at(now) >= at(start + length).min(at(lab_end)) {
                    prop_assert!(!last.holds_seat());
                }
                if last == TurnState::Active && state != TurnState::Active {
                    prop_assert!(at(now) >= at(start));
                }
            }
        }
    }
}
