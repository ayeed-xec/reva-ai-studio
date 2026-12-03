use serde_json::Value;
use studio_booking::domain::names::Pool;
use studio_booking::service::{self, HolderAction};
use studio_booking::{BOOK_RESEARCHER_SLICE, Booking, STUDENTS_SEE};
use studio_plugin::{Features, Persona, Plugin};

use crate::support::{Studio, TestResult, at};

#[tokio::test]
async fn students_lose_gpu_booking_only_when_the_policy_turns_it_off() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let booking = Booking::new(studio.desk());
    let features = Features::new();

    for persona in [Persona::Student, Persona::Researcher, Persona::Admin] {
        assert_eq!(booking.withheld(&features.policy(), persona), []);
    }

    features.set(&STUDENTS_SEE, &Value::Bool(false))?;

    assert_eq!(
        booking.withheld(&features.policy(), Persona::Student),
        [BOOK_RESEARCHER_SLICE]
    );
    assert_eq!(
        booking.withheld(&features.policy(), Persona::Researcher),
        []
    );
    assert_eq!(booking.withheld(&features.policy(), Persona::Faculty), []);
    Ok(())
}

#[tokio::test]
async fn sessions_still_end_on_time_while_booking_is_off() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let booking = Booking::new(studio.desk());

    let while_off: Vec<(&str, bool)> = booking
        .jobs()
        .iter()
        .map(|job| (job.kind(), job.runs_while_off()))
        .collect();

    assert_eq!(
        while_off,
        [
            ("booking.apply_time_rules", true),
            ("booking.reconcile", false)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn turning_booking_off_warns_about_sessions_running_and_bookings_still_to_start() -> TestResult
{
    let studio = Studio::with_student_slices(&["S3", "S4"]).await?;
    let desk = studio.desk();
    let booking = Booking::new(studio.desk());
    assert_eq!(
        booking.running_work(studio.plugin_state()).await?,
        Vec::<String>::new()
    );
    let diya = studio.person("Diya Patel", Pool::Student).await?;
    let ravi = studio.person("Ravi Kumar", Pool::Student).await?;
    let running = service::book(
        &desk,
        studio.pool(),
        diya,
        Pool::Student,
        at(10, 0),
        studio.now(),
    )
    .await?;
    service::book(
        &desk,
        studio.pool(),
        ravi,
        Pool::Student,
        at(10, 0),
        studio.now(),
    )
    .await?;
    studio.move_to(at(10, 5));
    service::act(
        &desk,
        studio.pool(),
        diya,
        Pool::Student,
        running.id,
        HolderAction::CheckIn,
        studio.now(),
    )
    .await?;

    let work = booking.running_work(studio.plugin_state()).await?;

    assert_eq!(
        work,
        [
            "1 booked GPU session is running. It keeps running until its booking ends.",
            "1 booking has not started yet. It is released if nobody checks in, because check-in closes while booking is off.",
        ]
    );
    Ok(())
}
