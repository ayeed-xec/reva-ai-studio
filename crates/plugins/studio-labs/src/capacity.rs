use serde::Serialize;
use time::OffsetDateTime;

use crate::domain::{ClassName, ClassSlotId, CohortId, Invalid, LabTitle, Rung};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeSlot {
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
}

impl TimeSlot {
    pub fn new(starts_at: OffsetDateTime, ends_at: OffsetDateTime) -> Result<Self, Invalid> {
        if ends_at <= starts_at {
            return Err(Invalid::new("ends_at", "the end must come after the start"));
        }
        Ok(Self { starts_at, ends_at })
    }

    pub fn starts_at(self) -> OffsetDateTime {
        self.starts_at
    }

    pub fn ends_at(self) -> OffsetDateTime {
        self.ends_at
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.starts_at < other.ends_at && other.starts_at < self.ends_at
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassSlot {
    pub id: ClassSlotId,
    pub cohort: CohortId,
    pub name: ClassName,
    pub period: TimeSlot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub class_slot: ClassSlotId,
    pub class_name: ClassName,
    pub lab_title: LabTitle,
    pub period: TimeSlot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CapacityCheck {
    Ready,
    Reserved,
    Conflict(Reservation),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "labs_capacity", rename_all = "snake_case")]
pub enum Capacity {
    Ready,
    Reserved,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error(
        "A lab that trains on the shared GPU needs a class session, because the GPU is reserved for the session's time. Choose a class session."
    )]
    ClassSlotRequired,
    #[error(
        "Class session {0} belongs to another batch. Choose a class session of the batch you are publishing to."
    )]
    OtherCohort(ClassName),
    #[error(
        "The shared training GPU is already reserved for {} ({}) at that time. Choose another class session, or change this lab to a shared model.",
        .0.class_name, .0.lab_title
    )]
    Conflict(Reservation),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssignmentWindow {
    pub opens_at: OffsetDateTime,
    pub due_at: OffsetDateTime,
}

impl AssignmentWindow {
    pub fn new(opens_at: OffsetDateTime, due_at: OffsetDateTime) -> Result<Self, Invalid> {
        if due_at <= opens_at {
            return Err(Invalid::new(
                "due_at",
                "the due time must come after the lab opens",
            ));
        }
        Ok(Self { opens_at, due_at })
    }
}

pub fn check(
    rung: Rung,
    class_slot: Option<&ClassSlot>,
    reservations: &[Reservation],
) -> Result<CapacityCheck, Refused> {
    match rung {
        Rung::CpuOnly | Rung::ClassModel | Rung::FrozenModel => Ok(CapacityCheck::Ready),
        Rung::TrainingSlice => {
            let slot = class_slot.ok_or(Refused::ClassSlotRequired)?;
            Ok(reservations
                .iter()
                .find(|held| held.class_slot != slot.id && held.period.overlaps(slot.period))
                .map_or(CapacityCheck::Reserved, |held| {
                    CapacityCheck::Conflict(held.clone())
                }))
        }
    }
}

pub fn plan_assignment(
    rung: Rung,
    cohort: CohortId,
    class_slot: Option<&ClassSlot>,
    reservations: &[Reservation],
) -> Result<Capacity, Refused> {
    if let Some(slot) = class_slot.filter(|slot| slot.cohort != cohort) {
        return Err(Refused::OtherCohort(slot.name.clone()));
    }
    match check(rung, class_slot, reservations)? {
        CapacityCheck::Ready => Ok(Capacity::Ready),
        CapacityCheck::Reserved => Ok(Capacity::Reserved),
        CapacityCheck::Conflict(held) => Err(Refused::Conflict(held)),
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;
    use uuid::Uuid;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    const CLASS_DAY: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

    fn period(start_hours: i64, hours: i64) -> Result<TimeSlot, Invalid> {
        let starts_at = CLASS_DAY + Duration::hours(start_hours);
        TimeSlot::new(starts_at, starts_at + Duration::hours(hours))
    }

    fn slot(name: &str, cohort: CohortId, period: TimeSlot) -> Result<ClassSlot, Invalid> {
        Ok(ClassSlot {
            id: ClassSlotId::generate(),
            cohort,
            name: ClassName::parse(name)?,
            period,
        })
    }

    fn held_by(slot: &ClassSlot, lab: &str) -> Result<Reservation, Invalid> {
        Ok(Reservation {
            class_slot: slot.id,
            class_name: slot.name.clone(),
            lab_title: LabTitle::parse(lab)?,
            period: slot.period,
        })
    }

    fn cohort() -> Result<CohortId, serde_json::Error> {
        serde_json::from_value(serde_json::Value::String(Uuid::now_v7().to_string()))
    }

    #[test]
    fn a_time_slot_must_end_after_it_starts() {
        assert!(TimeSlot::new(CLASS_DAY, CLASS_DAY).is_err());
        assert!(period(0, 1).is_ok());
    }

    #[test]
    fn back_to_back_slots_do_not_overlap() -> TestResult {
        assert!(!period(0, 1)?.overlaps(period(1, 1)?));
        assert!(period(0, 2)?.overlaps(period(1, 1)?));
        Ok(())
    }

    #[test]
    fn shared_model_labs_are_ready_without_a_class_slot() {
        for rung in [Rung::CpuOnly, Rung::ClassModel, Rung::FrozenModel] {
            assert_eq!(check(rung, None, &[]), Ok(CapacityCheck::Ready));
        }
    }

    #[test]
    fn a_training_lab_needs_a_class_slot() {
        assert_eq!(
            check(Rung::TrainingSlice, None, &[]),
            Err(Refused::ClassSlotRequired)
        );
    }

    #[test]
    fn a_training_lab_reserves_a_free_slice() -> TestResult {
        let batch_two = slot("Y3 Batch 2", cohort()?, period(0, 1)?)?;
        let earlier = slot("Y3 Batch 1", cohort()?, period(-1, 1)?)?;
        let held = [held_by(&earlier, "Vision transfer learning")?];

        assert_eq!(
            check(Rung::TrainingSlice, Some(&batch_two), &held),
            Ok(CapacityCheck::Reserved)
        );
        Ok(())
    }

    #[test]
    fn a_training_lab_conflicts_with_another_class_holding_the_slice() -> TestResult {
        let batch_one = slot("Y3 Batch 1", cohort()?, period(0, 1)?)?;
        let batch_two = slot("Y3 Batch 2", cohort()?, period(0, 2)?)?;
        let held = held_by(&batch_one, "G09 Tiny CNN")?;

        let answer = check(
            Rung::TrainingSlice,
            Some(&batch_two),
            std::slice::from_ref(&held),
        );

        assert_eq!(answer, Ok(CapacityCheck::Conflict(held)));
        Ok(())
    }

    #[test]
    fn a_second_training_lab_shares_its_own_class_slice() -> TestResult {
        let batch_one = slot("Y3 Batch 1", cohort()?, period(0, 1)?)?;
        let held = [held_by(&batch_one, "G09 Tiny CNN")?];

        assert_eq!(
            check(Rung::TrainingSlice, Some(&batch_one), &held),
            Ok(CapacityCheck::Reserved)
        );
        Ok(())
    }

    #[test]
    fn publishing_into_a_conflict_is_refused_naming_the_class() -> TestResult {
        let batch_one = slot("Y3 Batch 1", cohort()?, period(0, 1)?)?;
        let batch_two_cohort = cohort()?;
        let batch_two = slot("Y3 Batch 2", batch_two_cohort, period(0, 1)?)?;
        let held = [held_by(&batch_one, "G09 Tiny CNN")?];

        let refusal = plan_assignment(
            Rung::TrainingSlice,
            batch_two_cohort,
            Some(&batch_two),
            &held,
        )
        .err()
        .map(|refusal| refusal.to_string())
        .unwrap_or_default();

        assert!(refusal.contains("Y3 Batch 1"), "{refusal}");
        assert!(refusal.contains("G09 Tiny CNN"), "{refusal}");
        Ok(())
    }

    #[test]
    fn a_class_slot_of_another_cohort_is_refused() -> TestResult {
        let batch_one = slot("Y3 Batch 1", cohort()?, period(0, 1)?)?;

        assert_eq!(
            plan_assignment(Rung::ClassModel, cohort()?, Some(&batch_one), &[]),
            Err(Refused::OtherCohort(batch_one.name.clone()))
        );
        Ok(())
    }

    #[test]
    fn an_assignment_is_due_after_it_opens() {
        assert!(AssignmentWindow::new(CLASS_DAY, CLASS_DAY).is_err());
        assert!(AssignmentWindow::new(CLASS_DAY, CLASS_DAY + Duration::days(7)).is_ok());
    }
}
