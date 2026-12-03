use std::sync::Arc;

use studio_booking::domain::lifecycle::Stage;
use studio_booking::domain::names::{Minutes, Pool};
use studio_booking::error::BookingError;
use studio_booking::service;
use studio_plugin::UserId;
use time::OffsetDateTime;
use tokio::sync::Barrier;
use uuid::Uuid;

use crate::support::{Studio, TestResult, at, on};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_simultaneous_requests_for_one_slot_yield_exactly_one_booking() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let desk = Arc::new(studio.desk());
    for (round, hour) in [(0_u8, 10_u8), (1, 12), (2, 14), (3, 16), (4, 18), (5, 20)] {
        let first = studio
            .person(&format!("Student {round}a"), Pool::Student)
            .await?;
        let second = studio
            .person(&format!("Student {round}b"), Pool::Student)
            .await?;
        let barrier = Arc::new(Barrier::new(2));
        let requests = [first, second].map(|holder| {
            let (desk, db, barrier, now) = (
                Arc::clone(&desk),
                studio.pool().clone(),
                Arc::clone(&barrier),
                studio.now(),
            );
            tokio::spawn(async move {
                barrier.wait().await;
                service::book(&desk, &db, holder, Pool::Student, at(hour, 0), now).await
            })
        });
        let mut outcomes = Vec::new();
        for request in requests {
            outcomes.push(request.await?);
        }

        let booked = outcomes.iter().filter(|outcome| outcome.is_ok()).count();
        let refused = outcomes
            .iter()
            .filter(|outcome| matches!(outcome, Err(BookingError::NoFreeSlice(Pool::Student))))
            .count();
        assert_eq!((booked, refused), (1, 1), "round {round}: {outcomes:?}");
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn simultaneous_requests_fill_each_free_slice_once() -> TestResult {
    let studio = Studio::with_student_slices(&["S3", "S4"]).await?;
    let desk = Arc::new(studio.desk());
    let barrier = Arc::new(Barrier::new(6));
    let mut requests = Vec::new();
    for index in 0..6 {
        let holder = studio
            .person(&format!("Student {index}"), Pool::Student)
            .await?;
        let (desk, db, barrier, now) = (
            Arc::clone(&desk),
            studio.pool().clone(),
            Arc::clone(&barrier),
            studio.now(),
        );
        requests.push(tokio::spawn(async move {
            barrier.wait().await;
            service::book(&desk, &db, holder, Pool::Student, at(14, 0), now).await
        }));
    }
    let mut slices = Vec::new();
    for request in requests {
        if let Ok(booking) = request.await? {
            slices.push(booking.slice.map(|slice| slice.to_string()));
        }
    }

    slices.sort();
    assert_eq!(slices, [Some("S3".to_owned()), Some("S4".to_owned())]);
    Ok(())
}

#[tokio::test]
async fn the_database_refuses_a_second_live_booking_on_an_overlapping_slot() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let first = studio.person("Diya Patel", Pool::Student).await?;
    let second = studio.person("Karthik Nair", Pool::Student).await?;

    insert_confirmed(&studio, first, at(10, 0), at(12, 0)).await?;
    let overlapping = insert_confirmed(&studio, second, at(11, 0), at(13, 0)).await;
    let adjacent = insert_confirmed(&studio, second, at(12, 0), at(14, 0)).await;

    let code = overlapping.err().and_then(|error| {
        error
            .as_database_error()
            .and_then(|database| database.code().map(std::borrow::Cow::into_owned))
    });
    assert_eq!(code.as_deref(), Some("23P01"));
    assert!(adjacent.is_ok());
    Ok(())
}

#[tokio::test]
async fn a_person_holds_one_upcoming_booking_at_a_time() -> TestResult {
    let studio = Studio::with_student_slices(&["S3", "S4"]).await?;
    let desk = studio.desk();
    let diya = studio.person("Diya Patel", Pool::Student).await?;
    service::book(
        &desk,
        studio.pool(),
        diya,
        Pool::Student,
        at(10, 0),
        studio.now(),
    )
    .await?;

    let second = service::book(
        &desk,
        studio.pool(),
        diya,
        Pool::Student,
        on(4, 10, 0),
        studio.now(),
    )
    .await;
    let standby =
        service::join_standby(&desk, studio.pool(), diya, Pool::Student, studio.now()).await;

    assert!(matches!(second, Err(BookingError::AlreadyWaiting)));
    assert!(matches!(standby, Err(BookingError::AlreadyWaiting)));
    Ok(())
}

#[tokio::test]
async fn a_booking_beyond_the_balance_is_refused_with_the_hours_left() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let desk = studio.desk();
    let diya = studio.person("Diya Patel", Pool::Student).await?;
    let meera = studio
        .person_with_hours("Meera Iyer", Pool::Student, Minutes::new(90))
        .await?;

    let refused = service::book(
        &desk,
        studio.pool(),
        meera,
        Pool::Student,
        at(10, 0),
        studio.now(),
    )
    .await;
    let accepted = service::book(
        &desk,
        studio.pool(),
        diya,
        Pool::Student,
        at(10, 0),
        studio.now(),
    )
    .await?;

    assert_eq!(
        refused.err().map(|error| error.to_string()).as_deref(),
        Some(
            "You have 1 h 30 min of GPU time left and this needs 2 h. Ask your faculty member or the AI Lab administrators for more hours."
        )
    );
    assert!(matches!(accepted.stage, Stage::Confirmed(_)));
    Ok(())
}

async fn insert_confirmed(
    studio: &Studio,
    holder: UserId,
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO booking_bookings
             (id, user_id, pool, state, slice_id, starts_at, ends_at, created_at, updated_at)
         VALUES ($1, $2, 'student', 'confirmed', 'S3', $3, $4, $3, $3)",
    )
    .bind(Uuid::now_v7())
    .bind(holder.as_uuid())
    .bind(starts_at)
    .bind(ends_at)
    .execute(studio.pool())
    .await
    .map(|_| ())
}
