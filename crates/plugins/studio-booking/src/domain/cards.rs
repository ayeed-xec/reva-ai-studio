use std::fmt;

use serde::{Deserialize, Serialize};
use studio_ports::gpu::NodeName;
use time::{Duration, OffsetDateTime, Time, UtcOffset};

use super::names::SliceId;
use super::slot::TimeSlot;

pub const RESLICE_LEAD: Duration = Duration::minutes(30);
pub const RESLICE_LIMIT: Duration = Duration::minutes(15);
pub const SEARCH_STEP: Duration = Duration::minutes(30);
pub const LAB_OPENS_HOUR: u8 = 14;
pub const LAB_CLOSES_HOUR: u8 = 17;
pub const SMALL_CLASS: u32 = 20;
pub const MIDDLE_CLASS: u32 = 40;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "booking_card_size", rename_all = "snake_case")]
pub enum Size {
    Gb24,
    Gb48,
    Gb96,
}

impl Size {
    pub const ALL: [Self; 3] = [Self::Gb24, Self::Gb48, Self::Gb96];

    pub const fn gb(self) -> u16 {
        match self {
            Self::Gb24 => 24,
            Self::Gb48 => 48,
            Self::Gb96 => 96,
        }
    }

    pub fn from_gb(gb: u16) -> Option<Self> {
        Self::ALL.into_iter().find(|size| size.gb() == gb)
    }

    pub const fn profile(self) -> &'static str {
        match self {
            Self::Gb24 => "1g.24gb",
            Self::Gb48 => "2g.48gb",
            Self::Gb96 => "4g.96gb",
        }
    }

    pub const fn per_card(self) -> usize {
        match self {
            Self::Gb24 => 4,
            Self::Gb48 => 2,
            Self::Gb96 => 1,
        }
    }

    pub fn resource(self) -> String {
        format!("nvidia.com/mig-{}", self.profile())
    }

    pub fn layout(self) -> String {
        vec![self.profile(); self.per_card()].join(",")
    }

    pub const fn for_class(students: u32) -> Self {
        if students <= SMALL_CLASS {
            Self::Gb24
        } else if students <= MIDDLE_CLASS {
            Self::Gb48
        } else {
            Self::Gb96
        }
    }
}

impl fmt::Display for Size {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} GB", self.gb())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub id: SliceId,
    pub node: NodeName,
    pub gpu_index: u8,
    pub engine: String,
    pub serving_layout: String,
    pub lendable: bool,
    pub lab: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "booking_card_state", rename_all = "snake_case")]
pub enum CardState {
    Serving,
    Draining,
    Reslicing,
    Lent,
    Restoring,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardEvent {
    Drain,
    Idle,
    Resliced,
    Return,
    Restored,
    Keep,
    GiveUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a card that is {from:?} cannot take {event:?}")]
pub struct CardRefused {
    pub from: CardState,
    pub event: CardEvent,
}

pub fn next(state: CardState, event: CardEvent) -> Result<CardState, CardRefused> {
    match (state, event) {
        (CardState::Serving, CardEvent::Drain) => Ok(CardState::Draining),
        (CardState::Draining | CardState::Lent, CardEvent::Idle) => Ok(CardState::Reslicing),
        (CardState::Reslicing, CardEvent::Resliced) => Ok(CardState::Lent),
        (CardState::Lent, CardEvent::Return) | (CardState::Reslicing, CardEvent::GiveUp) => {
            Ok(CardState::Restoring)
        }
        (CardState::Restoring, CardEvent::Restored) | (CardState::Draining, CardEvent::Keep) => {
            Ok(CardState::Serving)
        }
        (from, event) => Err(CardRefused { from, event }),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    pub card: SliceId,
    pub size: Size,
    pub slot: TimeSlot,
    pub lab: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub size: Size,
    pub slot: TimeSlot,
    pub lab: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    Available {
        card: SliceId,
    },
    NextSlot {
        #[serde(with = "time::serde::rfc3339")]
        starts_at: OffsetDateTime,
        #[serde(with = "time::serde::rfc3339")]
        ends_at: OffsetDateTime,
    },
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub size_gb: u16,
    pub greyed: bool,
    #[serde(flatten)]
    pub answer: Answer,
}

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub offset: UtcOffset,
    pub now: OffsetDateTime,
    pub horizon: OffsetDateTime,
}

pub fn place(cards: &[Card], holds: &[Hold], request: Request, rules: Rules) -> Option<SliceId> {
    cards
        .iter()
        .filter(|card| card.lendable && fits(card, holds, request, rules))
        .map(|card| card.id.clone())
        .next()
}

pub fn answer(cards: &[Card], holds: &[Hold], request: Request, rules: Rules) -> Answer {
    if let Some(card) = place(cards, holds, request, rules) {
        return Answer::Available { card };
    }
    let length = request.slot.end() - request.slot.start();
    let mut start = request.slot.start() + SEARCH_STEP;
    while start < rules.horizon {
        if let Ok(slot) = TimeSlot::new(start, start + length) {
            let later = Request { slot, ..request };
            if place(cards, holds, later, rules).is_some() {
                return Answer::NextSlot {
                    starts_at: slot.start(),
                    ends_at: slot.end(),
                };
            }
        }
        start += SEARCH_STEP;
    }
    Answer::Unavailable
}

pub fn menu(cards: &[Card], holds: &[Hold], slot: TimeSlot, rules: Rules) -> Vec<Choice> {
    Size::ALL
        .into_iter()
        .map(|size| {
            let request = Request {
                size,
                slot,
                lab: false,
            };
            let answer = answer(cards, holds, request, rules);
            Choice {
                size_gb: size.gb(),
                greyed: !matches!(answer, Answer::Available { .. }),
                answer,
            }
        })
        .collect()
}

pub fn in_lab_hours(slot: TimeSlot, offset: UtcOffset) -> bool {
    lab_window(slot.start(), offset)
        .is_some_and(|window| slot.start() >= window.start() && slot.end() <= window.end())
}

pub fn touches_lab_hours(slot: TimeSlot, offset: UtcOffset) -> bool {
    let last = slot.end().to_offset(offset).date();
    let mut day = slot.start().to_offset(offset).date();
    loop {
        let window = lab_window(day.midnight().assume_offset(offset), offset);
        if window.is_some_and(|window| window.overlaps(slot)) {
            return true;
        }
        match day.next_day() {
            Some(next) if day < last => day = next,
            _ => return false,
        }
    }
}

fn lab_window(on: OffsetDateTime, offset: UtcOffset) -> Option<TimeSlot> {
    let date = on.to_offset(offset).date();
    let at = |hour| {
        Time::from_hms(hour, 0, 0)
            .ok()
            .map(|time| date.with_time(time).assume_offset(offset))
    };
    TimeSlot::new(at(LAB_OPENS_HOUR)?, at(LAB_CLOSES_HOUR)?).ok()
}

fn fits(card: &Card, holds: &[Hold], request: Request, rules: Rules) -> bool {
    if request.lab && !(card.lab && in_lab_hours(request.slot, rules.offset)) {
        return false;
    }
    if card.lab && !request.lab && touches_lab_hours(request.slot, rules.offset) {
        return false;
    }
    let on_card: Vec<&Hold> = holds.iter().filter(|hold| hold.card == card.id).collect();
    let overlapping: Vec<&&Hold> = on_card
        .iter()
        .filter(|hold| hold.slot.overlaps(request.slot))
        .collect();
    if overlapping
        .iter()
        .any(|hold| hold.size != request.size || hold.lab || request.lab)
    {
        return false;
    }
    if overlapping.len() >= request.size.per_card() {
        return false;
    }
    let continues = !request.lab
        && on_card.iter().any(|hold| {
            hold.size == request.size
                && !hold.lab
                && hold.slot.start() <= request.slot.start()
                && hold.slot.end() >= request.slot.start()
        });
    if !continues && request.slot.start() < rules.now + RESLICE_LEAD {
        return false;
    }
    on_card
        .iter()
        .filter(|hold| hold.size != request.size || hold.lab || request.lab)
        .all(|hold| {
            hold.slot.end() + RESLICE_LEAD <= request.slot.start()
                || request.slot.end() + RESLICE_LEAD <= hold.slot.start()
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobPhase {
    Running,
    Succeeded,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observed {
    pub state: CardState,
    pub layout: Option<Size>,
    pub wanted: Option<Size>,
    pub engine_pods: u32,
    pub sessions: u32,
    pub job: Option<JobPhase>,
    pub overdue: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    StopEngine,
    StartEngine,
    Slice(Size),
    Unslice,
    RestartExporter,
    StopSessions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub state: CardState,
    pub layout: Option<Size>,
    pub acts: Vec<Act>,
}

pub fn step(seen: Observed) -> Step {
    let stay = Step {
        state: seen.state,
        layout: seen.layout,
        acts: Vec::new(),
    };
    let to = |event, layout, acts: Vec<Act>| match next(seen.state, event) {
        Ok(state) => Step {
            state,
            layout,
            acts,
        },
        Err(_) => stay.clone(),
    };
    match (seen.state, seen.wanted) {
        (CardState::Serving, Some(size)) => to(CardEvent::Drain, Some(size), vec![Act::StopEngine]),
        (CardState::Serving, None) => stay,
        (CardState::Draining, None) => to(CardEvent::Keep, None, vec![Act::StartEngine]),
        (CardState::Draining, Some(size)) if idle(seen) => {
            to(CardEvent::Idle, Some(size), vec![Act::Slice(size)])
        }
        (CardState::Draining, Some(size)) => Step {
            layout: Some(size),
            ..stay
        },
        (CardState::Reslicing, wanted)
            if seen.job != Some(JobPhase::Succeeded) && (seen.overdue || wanted.is_none()) =>
        {
            to(CardEvent::GiveUp, None, vec![Act::Unslice])
        }
        (CardState::Reslicing | CardState::Restoring, _) => match seen.job {
            Some(JobPhase::Succeeded) if seen.state == CardState::Reslicing => {
                to(CardEvent::Resliced, seen.layout, vec![Act::RestartExporter])
            }
            Some(JobPhase::Succeeded) => to(
                CardEvent::Restored,
                None,
                vec![Act::RestartExporter, Act::StartEngine],
            ),
            Some(JobPhase::Failed) | None => Step {
                acts: vec![match seen.layout {
                    Some(size) if seen.state == CardState::Reslicing => Act::Slice(size),
                    _ => Act::Unslice,
                }],
                ..stay
            },
            Some(JobPhase::Running) => stay,
        },
        (CardState::Lent, wanted) if wanted == seen.layout => stay,
        (CardState::Lent, _) if seen.sessions > 0 => Step {
            acts: vec![Act::StopSessions],
            ..stay
        },
        (CardState::Lent, Some(size)) => to(CardEvent::Idle, Some(size), vec![Act::Slice(size)]),
        (CardState::Lent, None) => to(CardEvent::Return, None, vec![Act::Unslice]),
    }
}

fn idle(seen: Observed) -> bool {
    seen.engine_pods == 0 && seen.sessions == 0
}

pub fn node_layout(cards: &[(&Card, Option<Size>)]) -> String {
    let mut lines: Vec<(u8, String)> = cards
        .iter()
        .map(|(card, size)| {
            (
                card.gpu_index,
                size.map_or_else(|| card.serving_layout.clone(), Size::layout),
            )
        })
        .collect();
    lines.sort();
    lines
        .into_iter()
        .map(|(gpu, layout)| {
            [
                gpu.to_string(),
                " ".to_owned(),
                layout,
                "
"
                .to_owned(),
            ]
            .concat()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use time::{Date, Month, PrimitiveDateTime};

    use super::*;

    fn india() -> UtcOffset {
        UtcOffset::from_hms(5, 30, 0).unwrap_or(UtcOffset::UTC)
    }

    fn on(day: u8, hour: u8) -> OffsetDateTime {
        let date = Date::from_calendar_date(2026, Month::December, day).unwrap_or(Date::MIN);
        let time = Time::from_hms(hour, 0, 0).unwrap_or(Time::MIDNIGHT);
        PrimitiveDateTime::new(date, time).assume_offset(india())
    }

    fn card(id: &str, gpu: u8) -> Option<Card> {
        Some(Card {
            id: SliceId::new(id).ok()?,
            node: NodeName::new("worker-1").ok()?,
            gpu_index: gpu,
            engine: format!("engine-{id}"),
            serving_layout: "4g.96gb".to_owned(),
            lendable: true,
            lab: false,
        })
    }

    #[test]
    fn sizes_name_their_mig_profiles_and_counts() {
        assert_eq!(Size::Gb24.layout(), "1g.24gb,1g.24gb,1g.24gb,1g.24gb");
        assert_eq!(Size::Gb48.resource(), "nvidia.com/mig-2g.48gb");
        assert_eq!(Size::from_gb(12), None);
        assert_eq!(Size::for_class(12), Size::Gb24);
        assert_eq!(Size::for_class(35), Size::Gb48);
        assert_eq!(Size::for_class(60), Size::Gb96);
    }

    #[test]
    fn the_card_walks_its_states_in_order_only() {
        let mut state = CardState::Serving;
        for event in [
            CardEvent::Drain,
            CardEvent::Idle,
            CardEvent::Resliced,
            CardEvent::Return,
        ] {
            state = next(state, event).unwrap_or(state);
        }
        assert_eq!(state, CardState::Restoring);
        assert_eq!(next(state, CardEvent::Restored), Ok(CardState::Serving));
        assert!(next(CardState::Serving, CardEvent::Idle).is_err());
        assert!(next(CardState::Lent, CardEvent::Restored).is_err());
    }

    #[test]
    fn a_node_layout_has_one_line_per_gpu() -> Result<(), &'static str> {
        let c = card("C", 0).ok_or("test card")?;
        let d = card("D", 1).ok_or("test card")?;

        assert_eq!(
            node_layout(&[(&d, Some(Size::Gb48)), (&c, None)]),
            "0 4g.96gb\n1 2g.48gb,2g.48gb\n"
        );
        Ok(())
    }

    #[test]
    fn a_busy_card_drains_first_and_is_sliced_only_once_idle() {
        let seen = Observed {
            state: CardState::Serving,
            layout: None,
            wanted: Some(Size::Gb24),
            engine_pods: 1,
            sessions: 0,
            job: None,
            overdue: false,
        };
        let drained = step(seen);
        assert_eq!(drained.state, CardState::Draining);
        assert_eq!(drained.acts, vec![Act::StopEngine]);

        let busy = step(Observed {
            state: CardState::Draining,
            ..seen
        });
        assert_eq!(busy.state, CardState::Draining);
        assert_eq!(busy.acts.len(), 0);

        let idle = step(Observed {
            state: CardState::Draining,
            engine_pods: 0,
            ..seen
        });
        assert_eq!(idle.state, CardState::Reslicing);
        assert_eq!(idle.acts, vec![Act::Slice(Size::Gb24)]);
    }

    #[test]
    fn a_lent_card_with_sessions_stops_them_before_it_is_restored() {
        let seen = Observed {
            state: CardState::Lent,
            layout: Some(Size::Gb48),
            wanted: None,
            engine_pods: 0,
            sessions: 1,
            job: None,
            overdue: false,
        };
        assert_eq!(step(seen).acts, vec![Act::StopSessions]);
        let quiet = step(Observed {
            sessions: 0,
            ..seen
        });
        assert_eq!(quiet.state, CardState::Restoring);
        assert_eq!(quiet.acts, vec![Act::Unslice]);
    }

    #[test]
    fn a_reslice_that_runs_late_or_loses_its_hold_gives_up_and_restores() {
        let seen = Observed {
            state: CardState::Reslicing,
            layout: Some(Size::Gb48),
            wanted: Some(Size::Gb48),
            engine_pods: 0,
            sessions: 0,
            job: Some(JobPhase::Failed),
            overdue: false,
        };
        assert_eq!(step(seen).acts, vec![Act::Slice(Size::Gb48)]);
        for late in [
            Observed {
                overdue: true,
                ..seen
            },
            Observed {
                wanted: None,
                job: Some(JobPhase::Running),
                ..seen
            },
        ] {
            let given_up = step(late);
            assert_eq!(given_up.state, CardState::Restoring);
            assert_eq!(given_up.layout, None);
            assert_eq!(given_up.acts, vec![Act::Unslice]);
        }
        let done = step(Observed {
            overdue: true,
            job: Some(JobPhase::Succeeded),
            ..seen
        });
        assert_eq!(done.state, CardState::Lent);
    }

    #[test]
    fn a_different_size_on_the_same_card_waits_thirty_minutes_after_the_last()
    -> Result<(), Box<dyn std::error::Error>> {
        let d = card("D", 1).ok_or("test card")?;
        let rules = Rules {
            offset: india(),
            now: on(18, 8),
            horizon: on(19, 8),
        };
        let held = Hold {
            card: d.id.clone(),
            size: Size::Gb48,
            slot: TimeSlot::new(on(18, 10), on(18, 12))?,
            lab: false,
        };
        let request = Request {
            size: Size::Gb24,
            slot: TimeSlot::new(on(18, 12), on(18, 13))?,
            lab: false,
        };

        assert_eq!(
            answer(&[d], &[held], request, rules),
            Answer::NextSlot {
                starts_at: on(18, 12) + RESLICE_LEAD,
                ends_at: on(18, 13) + RESLICE_LEAD,
            }
        );
        Ok(())
    }

    #[test]
    fn lab_hours_run_from_two_to_five_local_time() {
        let offset = india();
        let lab = TimeSlot::new(on(18, 14), on(18, 17));
        let morning = TimeSlot::new(on(18, 10), on(18, 15));
        let overnight = TimeSlot::new(on(18, 17), on(19, 13));

        assert_eq!(lab.map(|slot| in_lab_hours(slot, offset)), Ok(true));
        assert_eq!(
            morning.map(|slot| touches_lab_hours(slot, offset)),
            Ok(true)
        );
        assert_eq!(
            overnight.map(|slot| touches_lab_hours(slot, offset)),
            Ok(false)
        );
    }
}
