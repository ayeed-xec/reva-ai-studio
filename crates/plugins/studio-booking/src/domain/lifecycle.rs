use std::fmt;

use serde::Serialize;
use time::{Duration, OffsetDateTime};

use super::lending::RECLAIM_NOTICE;
use super::names::Minutes;
use super::slot::TimeSlot;

pub const CHECK_IN_WINDOW: Duration = Duration::minutes(15);
pub const IDLE_LIMIT: Duration = Duration::minutes(20);
pub const SHORTEST_OFFER: Duration = Duration::minutes(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "booking_state", rename_all = "snake_case")]
pub enum BookingState {
    Standby,
    Confirmed,
    Active,
    Completed,
    Released,
    Cancelled,
    Reclaimed,
}

impl BookingState {
    pub fn is_ended(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Released | Self::Cancelled | Self::Reclaimed
        )
    }
}

impl fmt::Display for BookingState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Standby => "on the waiting list",
            Self::Confirmed => "confirmed",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Released => "released",
            Self::Cancelled => "cancelled",
            Self::Reclaimed => "reclaimed",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Session {
    pub checked_in_at: OffsetDateTime,
    pub started_at: Option<OffsetDateTime>,
    pub lost_at: Option<OffsetDateTime>,
    pub minutes_lost: Minutes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ending {
    pub checked_in_at: OffsetDateTime,
    pub started_at: Option<OffsetDateTime>,
    pub ended_at: OffsetDateTime,
    pub minutes_lost: Minutes,
}

impl Session {
    #[must_use]
    pub fn checked_in(at: OffsetDateTime) -> Self {
        Self {
            checked_in_at: at,
            started_at: None,
            lost_at: None,
            minutes_lost: Minutes::ZERO,
        }
    }

    fn lost_until(self, until: OffsetDateTime) -> Minutes {
        self.lost_at.map_or(self.minutes_lost, |lost| {
            self.minutes_lost
                .saturating_add(Minutes::between(lost, until))
        })
    }

    fn end_at(self, ended_at: OffsetDateTime) -> Ending {
        Ending {
            checked_in_at: self.checked_in_at,
            started_at: self.started_at,
            ended_at,
            minutes_lost: self.lost_until(ended_at),
        }
    }
}

impl Ending {
    pub fn held(self) -> Minutes {
        self.started_at.map_or(Minutes::ZERO, |started| {
            Minutes::between(started, self.ended_at).saturating_sub(self.minutes_lost)
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Milestones {
    pub checked_in_at: Option<OffsetDateTime>,
    pub session_started_at: Option<OffsetDateTime>,
    pub session_lost_at: Option<OffsetDateTime>,
    pub minutes_lost: Minutes,
    pub ended_at: Option<OffsetDateTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Standby,
    Confirmed(TimeSlot),
    Active(TimeSlot, Session),
    Completed(TimeSlot, Ending),
    Released(TimeSlot),
    Cancelled(Option<TimeSlot>),
    Reclaimed(TimeSlot, Ending),
}

impl Stage {
    pub fn state(self) -> BookingState {
        match self {
            Self::Standby => BookingState::Standby,
            Self::Confirmed(_) => BookingState::Confirmed,
            Self::Active(..) => BookingState::Active,
            Self::Completed(..) => BookingState::Completed,
            Self::Released(_) => BookingState::Released,
            Self::Cancelled(_) => BookingState::Cancelled,
            Self::Reclaimed(..) => BookingState::Reclaimed,
        }
    }

    pub fn slot(self) -> Option<TimeSlot> {
        match self {
            Self::Standby => None,
            Self::Cancelled(slot) => slot,
            Self::Confirmed(slot)
            | Self::Active(slot, _)
            | Self::Completed(slot, _)
            | Self::Released(slot)
            | Self::Reclaimed(slot, _) => Some(slot),
        }
    }

    pub fn milestones(self) -> Milestones {
        match self {
            Self::Active(_, session) => Milestones {
                checked_in_at: Some(session.checked_in_at),
                session_started_at: session.started_at,
                session_lost_at: session.lost_at,
                minutes_lost: session.minutes_lost,
                ended_at: None,
            },
            Self::Completed(_, ending) | Self::Reclaimed(_, ending) => Milestones {
                checked_in_at: Some(ending.checked_in_at),
                session_started_at: ending.started_at,
                session_lost_at: None,
                minutes_lost: ending.minutes_lost,
                ended_at: Some(ending.ended_at),
            },
            _ => Milestones::default(),
        }
    }

    pub fn ending(self) -> Option<Ending> {
        match self {
            Self::Completed(_, ending) | Self::Reclaimed(_, ending) => Some(ending),
            _ => None,
        }
    }

    pub fn frees_slot_early(self, now: OffsetDateTime) -> Option<TimeSlot> {
        match self {
            Self::Released(slot)
            | Self::Cancelled(Some(slot))
            | Self::Completed(slot, _)
            | Self::Reclaimed(slot, _) => slot
                .remainder_from(now)
                .filter(|rest| rest.end() - rest.start() >= SHORTEST_OFFER),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Offer(TimeSlot),
    CheckIn,
    SessionStarted,
    SessionLost,
    Release,
    SlotEnded,
    CheckInMissed,
    Cancel,
    Reclaim { idle_for: Duration },
    Recall,
}

impl Event {
    pub fn action(self) -> &'static str {
        match self {
            Self::Offer(_) => "offered a booking time",
            Self::CheckIn => "checked in",
            Self::SessionStarted => "given a running session",
            Self::SessionLost => "marked as having lost its session",
            Self::Release => "released",
            Self::SlotEnded => "ended when its booking time ran out",
            Self::CheckInMissed => "released for a missed check-in",
            Self::Cancel => "cancelled",
            Self::Reclaim { .. } => "reclaimed",
            Self::Recall => "recalled by the pool that owns the GPU",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Rejected {
    #[error("a booking that is {state} cannot be {action}")]
    NotAllowed {
        state: BookingState,
        action: &'static str,
    },
    #[error("check-in opens when the booking time starts")]
    CheckInNotOpen { opens_at: OffsetDateTime },
    #[error("check-in closed 15 minutes after the booking time started")]
    CheckInClosed { closed_at: OffsetDateTime },
    #[error("the rule does not apply until {}", studio_plugin::studio_date_time(*.due))]
    NotDue { due: OffsetDateTime },
    #[error("the booking time on offer has already ended")]
    SlotOver,
    #[error("the session has been idle for {idle_minutes} minutes, under the 20-minute limit")]
    NotIdleLongEnough { idle_minutes: i64 },
}

pub fn next(stage: Stage, event: Event, now: OffsetDateTime) -> Result<Stage, Rejected> {
    match (stage, event) {
        (Stage::Standby, Event::Offer(slot)) if slot.end() > now => Ok(Stage::Confirmed(slot)),
        (Stage::Standby, Event::Offer(_)) => Err(Rejected::SlotOver),
        (Stage::Standby, Event::Cancel) => Ok(Stage::Cancelled(None)),
        (Stage::Confirmed(slot), Event::CheckIn) => check_in(slot, now),
        (Stage::Confirmed(slot), Event::CheckInMissed) => miss_check_in(slot, now),
        (Stage::Confirmed(slot), Event::Cancel) => Ok(Stage::Cancelled(Some(slot))),
        (Stage::Active(slot, session), Event::SessionStarted) if session.started_at.is_none() => {
            Ok(Stage::Active(
                slot,
                Session {
                    started_at: Some(now.min(slot.end())),
                    ..session
                },
            ))
        }
        (Stage::Active(slot, session), Event::SessionStarted) if session.lost_at.is_some() => {
            Ok(Stage::Active(
                slot,
                Session {
                    lost_at: None,
                    minutes_lost: session.lost_until(now.min(slot.end())),
                    ..session
                },
            ))
        }
        (Stage::Active(slot, session), Event::SessionLost)
            if session.started_at.is_some() && session.lost_at.is_none() =>
        {
            Ok(Stage::Active(
                slot,
                Session {
                    lost_at: Some(now.min(slot.end())),
                    ..session
                },
            ))
        }
        (Stage::Active(slot, session), Event::Release) => {
            Ok(Stage::Completed(slot, session.end_at(now.min(slot.end()))))
        }
        (Stage::Active(slot, session), Event::SlotEnded) => {
            if now >= slot.end() {
                Ok(Stage::Completed(slot, session.end_at(slot.end())))
            } else {
                Err(Rejected::NotDue { due: slot.end() })
            }
        }
        (Stage::Active(slot, session), Event::Reclaim { idle_for }) => {
            if idle_for >= IDLE_LIMIT {
                Ok(Stage::Reclaimed(slot, session.end_at(now.min(slot.end()))))
            } else {
                Err(Rejected::NotIdleLongEnough {
                    idle_minutes: idle_for.whole_minutes(),
                })
            }
        }
        (Stage::Confirmed(slot), Event::Recall) => Ok(recall_confirmed(slot, now)),
        (Stage::Active(slot, session), Event::Recall) => {
            Ok(Stage::Active(shorten_to_notice(slot, now), session))
        }
        (stage, event) => Err(Rejected::NotAllowed {
            state: stage.state(),
            action: event.action(),
        }),
    }
}

pub fn check_in_closes(slot: TimeSlot) -> OffsetDateTime {
    slot.start().saturating_add(CHECK_IN_WINDOW).min(slot.end())
}

fn check_in(slot: TimeSlot, now: OffsetDateTime) -> Result<Stage, Rejected> {
    if now < slot.start() {
        return Err(Rejected::CheckInNotOpen {
            opens_at: slot.start(),
        });
    }
    let closes = check_in_closes(slot);
    if now >= closes {
        return Err(Rejected::CheckInClosed { closed_at: closes });
    }
    Ok(Stage::Active(slot, Session::checked_in(now)))
}

pub fn recall_stop(now: OffsetDateTime) -> OffsetDateTime {
    now.saturating_add(RECLAIM_NOTICE)
}

fn shorten_to_notice(slot: TimeSlot, now: OffsetDateTime) -> TimeSlot {
    let stop = recall_stop(now);
    if slot.end() > stop {
        TimeSlot::new(slot.start(), stop).unwrap_or(slot)
    } else {
        slot
    }
}

fn recall_confirmed(slot: TimeSlot, now: OffsetDateTime) -> Stage {
    if slot.start() >= recall_stop(now) {
        Stage::Cancelled(Some(slot))
    } else {
        Stage::Confirmed(shorten_to_notice(slot, now))
    }
}

fn miss_check_in(slot: TimeSlot, now: OffsetDateTime) -> Result<Stage, Rejected> {
    let closes = check_in_closes(slot);
    if now >= closes {
        Ok(Stage::Released(slot))
    } else {
        Err(Rejected::NotDue { due: closes })
    }
}
