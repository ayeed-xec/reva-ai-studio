use proptest::prelude::*;
use studio_planner::capacity::{
    Fit, check, fits, gpu_minutes_needed, gpu_minutes_offered, rotation, seats, slots_per_student,
};
use studio_planner::contract::Kind;
use studio_planner::settings::PlannerSettings;

#[test]
fn a_hundred_students_in_three_hours_on_thirty_two_seats_make_four_groups_of_forty_five_minutes() {
    let plan = rotation(100, 180, 32, 5);

    let plan = plan.map(|plan| (plan.groups, plan.turn_minutes, plan.working_minutes));
    assert_eq!(plan, Some((4, 45, 40)));
}

#[test]
fn sixty_students_rotate_by_seat_count_and_lab_length() {
    let shape = |students, minutes, seats| {
        rotation(students, minutes, seats, 5)
            .map(|plan| (plan.groups, plan.turn_minutes, plan.working_minutes))
    };

    assert_eq!(shape(60, 180, 32), Some((2, 90, 85)));
    assert_eq!(shape(60, 180, 16), Some((4, 45, 40)));
    assert_eq!(shape(60, 180, 8), Some((8, 22, 17)));
    assert_eq!(shape(60, 120, 32), Some((2, 60, 55)));
}

#[test]
fn eight_shares_seat_thirty_two_sixteen_or_eight_students() {
    let settings = PlannerSettings::default();

    assert_eq!(settings.lab_shares(), 8);
    assert_eq!(seats(8, 1), 32);
    assert_eq!(seats(8, 2), 16);
    assert_eq!(seats(8, 4), 8);
}

#[test]
fn measured_memory_decides_how_many_students_share_a_slice() {
    let settings = PlannerSettings::default();

    assert_eq!(slots_per_student(4_000, &settings), Some(1));
    assert_eq!(slots_per_student(8_000, &settings), Some(2));
    assert_eq!(slots_per_student(18_000, &settings), Some(4));
    assert_eq!(slots_per_student(24_000, &settings), None);
}

#[test]
fn a_lab_is_approved_at_eighty_five_percent_and_not_above() {
    assert_eq!(fits(85, 100, 85), Fit::Fits);
    assert_eq!(fits(86, 100, 85), Fit::OverThreshold);
}

#[test]
fn the_worked_lab_fits_when_each_student_needs_thirty_gpu_minutes() {
    let settings = PlannerSettings::default();

    let (fit, plan) = check(100, 180, 30, 4_000, &settings);

    assert_eq!(fit, Fit::Fits);
    assert_eq!(plan.map(|plan| plan.groups), Some(4));
    assert_eq!(gpu_minutes_needed(100, 30, &settings), 3_600);
    assert_eq!(gpu_minutes_offered(32, 180), 5_760);
}

#[test]
fn too_much_memory_is_reported_before_booking() {
    let (fit, plan) = check(100, 180, 30, 30_000, &PlannerSettings::default());

    assert_eq!(fit, Fit::TooMuchMemory);
    assert_eq!(plan, None);
}

#[test]
fn confirmed_labs_come_before_catch_up_practice_and_personal_use() {
    let mut kinds = vec![Kind::Personal, Kind::Practice, Kind::CatchUp, Kind::Lab];
    kinds.sort_by_key(|kind| kind.priority());

    assert_eq!(
        kinds,
        vec![Kind::Lab, Kind::CatchUp, Kind::Practice, Kind::Personal]
    );
}

#[test]
fn settings_default_to_the_unconfirmed_choices() {
    let settings = PlannerSettings::default();

    assert!(!settings.labs_borrow_research_gpu);
    assert_eq!(settings.practice_minutes_per_week, 60);
    assert!(settings.mark_ai_cells);
    assert!(settings.editable_on_cpu_until_due);
}

proptest! {
    #[test]
    fn every_student_gets_a_turn_and_turns_fill_the_lab(
        students in 1_u32..400,
        lab_minutes in 30_u32..400,
        seats in 1_u32..64,
    ) {
        if let Some(plan) = rotation(students, lab_minutes, seats, 5) {
            prop_assert!(plan.groups * plan.seats >= students);
            prop_assert!((plan.groups - 1) * plan.seats < students);
            prop_assert!(plan.groups * plan.turn_minutes <= lab_minutes);
            prop_assert!(plan.working_minutes + 5 == plan.turn_minutes);
        }
    }

    #[test]
    fn approval_never_exceeds_the_threshold(needed in 0_u32..100_000, offered in 0_u32..100_000) {
        if fits(needed, offered, 85) == Fit::Fits {
            prop_assert!(u64::from(needed) * 100 <= u64::from(offered) * 85);
        }
    }

    #[test]
    fn a_student_never_gets_less_memory_than_measured(memory in 1_u32..30_000) {
        let settings = PlannerSettings::default();
        if let Some(slots) = slots_per_student(memory, &settings) {
            prop_assert!(u64::from(memory) * 4 <= u64::from(settings.share_gb) * 1024 * u64::from(slots));
        }
    }
}

#[test]
fn a_lab_too_short_for_its_groups_never_fits() {
    let (fit, plan) = check(400, 20, 1, 4_000, &PlannerSettings::default());

    assert_eq!(fit, Fit::OverThreshold);
    assert_eq!(plan, None);
}

#[test]
fn out_of_range_settings_are_refused() {
    let settings = PlannerSettings {
        approval_threshold_percent: 150,
        ..PlannerSettings::default()
    };

    assert!(!settings.is_valid());
    assert!(PlannerSettings::default().is_valid());
}

mod shaped {
    use studio_planner::capacity::{Shape, ShapeError, shaped_rotation};

    fn two_hours(shape: Shape) -> Result<(u32, u32, u32), ShapeError> {
        shaped_rotation(60, 120, 32, 5, shape)
            .map(|plan| (plan.groups, plan.turn_minutes, plan.working_minutes))
    }

    #[test]
    fn a_two_hour_lab_for_sixty_students_on_thirty_two_seats_defaults_to_two_hour_long_groups() {
        assert_eq!(two_hours(Shape::default()), Ok((2, 60, 55)));
    }

    #[test]
    fn four_groups_give_thirty_minute_turns_with_twenty_five_working() {
        let shape = Shape {
            groups: Some(4),
            ..Shape::default()
        };
        assert_eq!(two_hours(shape), Ok((4, 30, 25)));
    }

    #[test]
    fn a_forty_minute_turn_makes_three_groups() {
        let shape = Shape {
            turn_minutes: Some(40),
            ..Shape::default()
        };
        assert_eq!(two_hours(shape), Ok((3, 40, 35)));
    }

    #[test]
    fn changeover_and_seat_cap_follow_the_override() {
        let shape = Shape {
            changeover_minutes: Some(10),
            seat_cap: Some(20),
            ..Shape::default()
        };
        assert_eq!(two_hours(shape), Ok((3, 40, 30)));
    }

    #[test]
    fn invalid_splits_are_refused() {
        let refused = |shape| two_hours(shape).is_err();
        assert!(refused(Shape {
            groups: Some(1),
            ..Shape::default()
        }));
        assert!(refused(Shape {
            turn_minutes: Some(5),
            ..Shape::default()
        }));
        assert!(refused(Shape {
            groups: Some(3),
            turn_minutes: Some(50),
            ..Shape::default()
        }));
        assert!(refused(Shape {
            groups: Some(30),
            ..Shape::default()
        }));
        assert!(refused(Shape {
            seat_cap: Some(0),
            ..Shape::default()
        }));
        assert!(refused(Shape {
            seat_cap: Some(33),
            ..Shape::default()
        }));
    }
}
