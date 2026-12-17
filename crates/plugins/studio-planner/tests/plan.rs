use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use studio_planner::plan::{BusyTurn, Calendar, LabInput, plan_lab};
use studio_planner::settings::PlannerSettings;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn start() -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + Duration::days(20_000)
}

fn shares(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("share-{index}")).collect()
}

fn overlaps(a: &BusyTurn, b: &BusyTurn) -> bool {
    a.starts_at < b.ends_at && b.starts_at < a.ends_at
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn plans_never_double_book_and_give_every_student_their_minutes(
        students in 1_usize..200,
        lab_minutes in 30_u32..300,
        gpu_minutes in 5_u32..60,
        slots in prop::sample::select(vec![1_u32, 2, 4]),
        share_count in 1_usize..9,
        existing in prop::collection::vec((0_usize..8, 0_u8..4, 0_i64..240, 10_i64..120, prop::option::of(0_usize..200)), 0..12),
        blocks in prop::collection::vec((0_i64..300, 5_i64..60), 0..2),
    ) {
        let settings = PlannerSettings::default();
        let shares = shares(share_count);
        let people: Vec<Uuid> = (0..students).map(|_| Uuid::new_v4()).collect();
        let mut calendar = Calendar::default();
        for (share, slot, offset, length, owner) in existing {
            let starts_at = start() + Duration::minutes(offset);
            calendar.turns.push(BusyTurn {
                share_id: format!("share-{}", share % share_count),
                slot,
                user_id: owner.and_then(|index| people.get(index).copied()),
                starts_at,
                ends_at: starts_at + Duration::minutes(length),
            });
        }
        for (offset, length) in blocks {
            let starts_at = start() + Duration::minutes(offset);
            calendar.blocks.push((starts_at, starts_at + Duration::minutes(length)));
        }
        let input = LabInput {
            students: &people,
            starts_at: start(),
            minutes: lab_minutes,
            gpu_minutes,
            slots_per_student: slots,
            shares: &shares,
            ignore_blocks: false,
            shape: studio_planner::capacity::Shape::default(),
        };
        let outcome = plan_lab(&input, &calendar, &settings, 85);
        if let Some(plan) = &outcome.plan {
            let planned: Vec<BusyTurn> = plan
                .turns
                .iter()
                .map(|turn| BusyTurn {
                    share_id: turn.share_id.clone(),
                    slot: turn.slot,
                    user_id: Some(turn.user_id),
                    starts_at: turn.starts_at,
                    ends_at: turn.ends_at,
                })
                .collect();
            let everything: Vec<&BusyTurn> = planned.iter().chain(calendar.turns.iter()).collect();
            for (index, a) in planned.iter().enumerate() {
                for b in &everything[index + 1..] {
                    if a.share_id == b.share_id && a.slot == b.slot {
                        prop_assert!(!overlaps(a, b), "seat {} {} double booked", a.share_id, a.slot);
                    }
                }
                if outcome.fits() {
                    for other in &calendar.turns {
                        if other.user_id == a.user_id {
                            prop_assert!(!overlaps(a, other), "student in two places");
                        }
                    }
                    for (from, to) in &calendar.blocks {
                        prop_assert!(!(a.starts_at < *to && *from < a.ends_at), "turn inside a block");
                    }
                }
            }
            let mut rows: BTreeMap<Uuid, Vec<&BusyTurn>> = BTreeMap::new();
            for turn in &planned {
                if let Some(user) = turn.user_id {
                    rows.entry(user).or_default().push(turn);
                }
            }
            prop_assert_eq!(rows.len(), students);
            for turns in rows.values() {
                prop_assert_eq!(turns.len(), slots as usize);
                let windows: BTreeSet<_> = turns.iter().map(|turn| (turn.starts_at, turn.ends_at)).collect();
                prop_assert_eq!(windows.len(), 1);
                let first = turns.iter().map(|turn| turn.slot).min().unwrap_or(0);
                prop_assert_eq!(u32::from(first) % slots, 0);
                prop_assert!(turns.iter().all(|turn| turn.share_id == turns[0].share_id));
                let length = turns[0].ends_at - turns[0].starts_at;
                if outcome.fits() {
                    prop_assert!(length >= Duration::minutes(i64::from(outcome.per_student)));
                }
                prop_assert!(turns[0].ends_at <= start() + Duration::minutes(i64::from(lab_minutes)));
            }
        }
    }
}
