pub(crate) mod store;

use std::num::NonZeroU32;

use studio_plugin::{Caller, PluginState};
use studio_ports::live_class::{ModelUse, WorkProgress, WorkState};
use studio_ports::roster::{BatchId, Roster, RosterEntry};
use time::OffsetDateTime;

use crate::access::teaches_batch;
use crate::capacity::ClassSlot;
use crate::domain::ClassSlotId;
use crate::error::LabError;
use crate::store as labs_store;

pub(crate) struct LivePorts<'a> {
    pub roster: &'a dyn Roster,
    pub work: &'a dyn WorkProgress,
    pub model: &'a dyn ModelUse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Standing {
    Stuck,
    Working,
    Done,
    NotSignedIn,
}

pub(crate) struct LiveStudent {
    pub entry: RosterEntry,
    pub here: bool,
    pub requests: u32,
    pub standing: Standing,
    pub graded: u32,
    pub expected: u32,
}

pub(crate) struct LiveClass {
    pub slot: ClassSlot,
    pub running: bool,
    pub students: Vec<LiveStudent>,
    pub waiting: u32,
    pub usual_answer_tokens: NonZeroU32,
    pub class_answer_tokens: Option<NonZeroU32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tally {
    pub on_class_list: u32,
    pub not_signed_in: u32,
    pub here: u32,
    pub done: u32,
    pub working: u32,
    pub stuck: u32,
}

impl LiveClass {
    pub(crate) fn tally(&self) -> Tally {
        let mut tally = Tally::default();
        for student in &self.students {
            tally.on_class_list = tally.on_class_list.saturating_add(1);
            if student.here {
                tally.here = tally.here.saturating_add(1);
            }
            let count = match student.standing {
                Standing::NotSignedIn => &mut tally.not_signed_in,
                Standing::Done => &mut tally.done,
                Standing::Working => &mut tally.working,
                Standing::Stuck => &mut tally.stuck,
            };
            *count = count.saturating_add(1);
        }
        tally
    }

    pub(crate) fn current_answer_tokens(&self) -> NonZeroU32 {
        self.class_answer_tokens.unwrap_or(self.usual_answer_tokens)
    }
}

fn standing_of(state: WorkState) -> Standing {
    match state {
        WorkState::Done => Standing::Done,
        WorkState::Working => Standing::Working,
        WorkState::Stuck => Standing::Stuck,
    }
}

async fn taught_slot(
    state: &PluginState,
    caller: &Caller,
    id: ClassSlotId,
) -> Result<ClassSlot, LabError> {
    let slot = labs_store::find_class_slot(state.db.pool(), id)
        .await?
        .ok_or(LabError::ClassSlotNotFound)?;
    teaches_batch(caller, slot.cohort)?;
    Ok(slot)
}

pub(crate) async fn watch(
    state: &PluginState,
    caller: &Caller,
    ports: &LivePorts<'_>,
    id: ClassSlotId,
) -> Result<LiveClass, LabError> {
    let slot = taught_slot(state, caller, id).await?;
    let now = state.clock.now();
    let entries = ports
        .roster
        .students_of(BatchId::from_uuid(slot.cohort.as_uuid()))
        .await?;
    let people: Vec<_> = entries.iter().filter_map(|entry| entry.person).collect();
    let assignments = store::assignments_in_session(state.db.pool(), &slot).await?;
    let progress = ports.work.progress(&people, &assignments).await?;
    let since = slot.period.starts_at();
    let usage = ports
        .model
        .usage(
            &people,
            slot.id.as_uuid(),
            since,
            now.min(slot.period.ends_at()),
        )
        .await?;
    let mut students: Vec<LiveStudent> = entries
        .into_iter()
        .map(|entry| {
            let found = entry.person.and_then(|person| {
                let work = progress.iter().find(|work| work.student == person)?;
                let used = usage.people.iter().find(|used| used.person == person)?;
                Some((work, used))
            });
            match found {
                Some((work, used)) => LiveStudent {
                    here: used.here,
                    requests: used.requests,
                    standing: standing_of(work.state),
                    graded: work.graded,
                    expected: work.expected,
                    entry,
                },
                None => LiveStudent {
                    entry,
                    here: false,
                    requests: 0,
                    standing: Standing::NotSignedIn,
                    graded: 0,
                    expected: 0,
                },
            }
        })
        .collect();
    students.sort_by(|left, right| {
        left.standing
            .cmp(&right.standing)
            .then_with(|| left.entry.roll_number.cmp(&right.entry.roll_number))
    });
    Ok(LiveClass {
        running: running(&slot, now),
        slot,
        students,
        waiting: usage.waiting,
        usual_answer_tokens: usage.usual_answer_tokens,
        class_answer_tokens: usage.class_answer_tokens,
    })
}

pub(crate) async fn set_answer_length(
    state: &PluginState,
    caller: &Caller,
    model: &dyn ModelUse,
    id: ClassSlotId,
    tokens: NonZeroU32,
) -> Result<(), LabError> {
    let slot = taught_slot(state, caller, id).await?;
    Ok(model.set_answer_length(slot.id.as_uuid(), tokens).await?)
}

pub(crate) async fn restore_answer_length(
    state: &PluginState,
    caller: &Caller,
    model: &dyn ModelUse,
    id: ClassSlotId,
) -> Result<(), LabError> {
    let slot = taught_slot(state, caller, id).await?;
    Ok(model.restore_answer_length(slot.id.as_uuid()).await?)
}

fn running(slot: &ClassSlot, now: OffsetDateTime) -> bool {
    slot.period.starts_at() <= now && now < slot.period.ends_at()
}
