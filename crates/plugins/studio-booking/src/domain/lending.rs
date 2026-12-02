use std::num::NonZeroU16;

use studio_plugin::UserId;
use time::{Duration, OffsetDateTime};

use super::names::{BookingId, Pool, SliceId};
use super::slice::Slice;

pub const RECLAIM_NOTICE: Duration = Duration::minutes(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Switches {
    student_lends: bool,
    researcher_lends: bool,
}

impl Switches {
    pub const fn new(student_lends: bool, researcher_lends: bool) -> Self {
        Self {
            student_lends,
            researcher_lends,
        }
    }

    pub const fn lends(self, lender: Pool) -> bool {
        match lender {
            Pool::Student => self.student_lends,
            Pool::Researcher => self.researcher_lends,
        }
    }

    #[must_use]
    pub const fn with(self, lender: Pool, enabled: bool) -> Self {
        match lender {
            Pool::Student => Self::new(enabled, self.researcher_lends),
            Pool::Researcher => Self::new(self.student_lends, enabled),
        }
    }
}

pub fn lender_for(borrower: Pool, switches: Switches) -> Option<Pool> {
    let lender = borrower.other();
    switches.lends(lender).then_some(lender)
}

pub fn size_needed(slices: &[Slice], pool: Pool) -> Option<NonZeroU16> {
    slices
        .iter()
        .filter(|slice| slice.pool == pool && slice.bookable)
        .map(|slice| slice.size_gb)
        .min()
}

pub fn notice_fits_before(owner_start: OffsetDateTime, now: OffsetDateTime) -> bool {
    owner_start - now >= RECLAIM_NOTICE
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoanStage {
    Lent,
    Noticed {
        at: OffsetDateTime,
        stops_at: OffsetDateTime,
    },
    Ended {
        at: OffsetDateTime,
    },
}

impl LoanStage {
    pub fn stops_at(self) -> Option<OffsetDateTime> {
        match self {
            Self::Noticed { stops_at, .. } => Some(stops_at),
            _ => None,
        }
    }

    pub fn noticed_at(self) -> Option<OffsetDateTime> {
        match self {
            Self::Noticed { at, .. } => Some(at),
            _ => None,
        }
    }

    pub fn ended_at(self) -> Option<OffsetDateTime> {
        match self {
            Self::Ended { at } => Some(at),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoanEvent {
    GiveNotice,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LoanRefused {
    #[error("the borrower has already been told this GPU is wanted back")]
    AlreadyNoticed,
    #[error("this loan has already ended")]
    AlreadyEnded,
}

pub fn next(
    stage: LoanStage,
    event: LoanEvent,
    now: OffsetDateTime,
) -> Result<LoanStage, LoanRefused> {
    match (stage, event) {
        (LoanStage::Ended { .. }, _) => Err(LoanRefused::AlreadyEnded),
        (LoanStage::Noticed { .. }, LoanEvent::GiveNotice) => Err(LoanRefused::AlreadyNoticed),
        (LoanStage::Lent, LoanEvent::GiveNotice) => Ok(LoanStage::Noticed {
            at: now,
            stops_at: now.saturating_add(RECLAIM_NOTICE),
        }),
        (_, LoanEvent::End) => Ok(LoanStage::Ended { at: now }),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loan {
    pub booking: BookingId,
    pub borrower: UserId,
    pub borrower_pool: Pool,
    pub lender_pool: Pool,
    pub slice: SliceId,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
    pub stage: LoanStage,
}

#[cfg(test)]
mod tests {
    use time::{Duration, OffsetDateTime};

    use super::{
        LoanEvent, LoanRefused, LoanStage, Switches, lender_for, next, notice_fits_before,
    };
    use crate::domain::names::Pool;

    fn minute(offset: i64) -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH + Duration::minutes(offset)
    }

    #[test]
    fn nobody_borrows_while_both_switches_are_off() {
        let off = Switches::default();

        assert_eq!(lender_for(Pool::Student, off), None);
        assert_eq!(lender_for(Pool::Researcher, off), None);
    }

    #[test]
    fn each_switch_opens_one_direction_only() {
        let students_lend = Switches::default().with(Pool::Student, true);

        assert_eq!(
            lender_for(Pool::Researcher, students_lend),
            Some(Pool::Student)
        );
        assert_eq!(lender_for(Pool::Student, students_lend), None);
    }

    #[test]
    fn notice_must_leave_five_whole_minutes_before_the_owner_starts() {
        assert!(notice_fits_before(minute(15), minute(10)));
        assert!(!notice_fits_before(minute(14), minute(10)));
    }

    #[test]
    fn a_loan_is_noticed_once_and_ends_once() {
        let noticed = next(LoanStage::Lent, LoanEvent::GiveNotice, minute(10));

        assert_eq!(
            noticed,
            Ok(LoanStage::Noticed {
                at: minute(10),
                stops_at: minute(15)
            })
        );
        assert_eq!(
            noticed.and_then(|stage| next(stage, LoanEvent::GiveNotice, minute(11))),
            Err(LoanRefused::AlreadyNoticed)
        );
        let ended = noticed.and_then(|stage| next(stage, LoanEvent::End, minute(15)));
        assert_eq!(ended, Ok(LoanStage::Ended { at: minute(15) }));
        assert_eq!(
            ended.and_then(|stage| next(stage, LoanEvent::End, minute(16))),
            Err(LoanRefused::AlreadyEnded)
        );
    }
}
