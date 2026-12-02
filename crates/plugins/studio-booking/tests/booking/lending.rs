use axum::http::{Method, StatusCode};
use serde_json::Value;
use serde_json::json;
use studio_booking::clock;
use studio_booking::domain::lifecycle::Stage;
use studio_booking::domain::names::{BookingId, Minutes, Pool};
use studio_booking::error::BookingError;
use studio_booking::lending;
use studio_booking::service::{self, HolderAction};
use studio_booking::sessions::workload_name;
use studio_compute::names::Namespace;
use studio_compute::provider::ComputeProvider;
use studio_plugin::UserId;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::support::{SESSIONS, Studio, TestResult, admin, at, student};

fn slot_borrowable(
    board: &Value,
    starts_at: OffsetDateTime,
) -> Result<bool, Box<dyn std::error::Error>> {
    for slot in board["days"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|day| day["slots"].as_array().into_iter().flatten())
    {
        let begins = OffsetDateTime::parse(slot["starts_at"].as_str().ok_or("no time")?, &Rfc3339)?;
        if begins == starts_at {
            return Ok(slot["borrowable"].as_bool().unwrap_or_default());
        }
    }
    Err("the board has no such slot".into())
}

async fn book(
    studio: &Studio,
    holder: UserId,
    pool: Pool,
    starts_at: OffsetDateTime,
) -> Result<studio_booking::domain::booking::Booking, BookingError> {
    service::book(
        &studio.desk(),
        studio.pool(),
        holder,
        pool,
        starts_at,
        studio.now(),
    )
    .await
}

async fn check_in(
    studio: &Studio,
    holder: UserId,
    pool: Pool,
    booking: BookingId,
) -> Result<Stage, BookingError> {
    let moved = service::act(
        &studio.desk(),
        studio.pool(),
        holder,
        pool,
        booking,
        HolderAction::CheckIn,
        studio.now(),
    )
    .await?;
    Ok(moved.stage)
}

async fn lend(studio: &Studio, lender: Pool) -> TestResult {
    let operator = studio.person("Operator", Pool::Student).await?;
    lending::set_switch(studio.pool(), operator, lender, true, studio.now()).await?;
    Ok(())
}

async fn loan_count(studio: &Studio) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM booking_loans")
        .fetch_one(studio.pool())
        .await
}

async fn audited(studio: &Studio, booking: BookingId, what: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE path = $1")
        .bind(format!("/booking/loans/{booking}/{what}"))
        .fetch_one(studio.pool())
        .await
}

async fn slot_end(studio: &Studio, booking: BookingId) -> Result<OffsetDateTime, sqlx::Error> {
    sqlx::query_scalar("SELECT ends_at FROM booking_bookings WHERE id = $1")
        .bind(booking.as_uuid())
        .fetch_one(studio.pool())
        .await
}

async fn running(studio: &Studio, booking: BookingId) -> Result<bool, Box<dyn std::error::Error>> {
    Ok(studio
        .compute
        .workload(&Namespace::new(SESSIONS)?, &workload_name(booking)?)
        .await?
        .is_some())
}

#[tokio::test]
async fn with_lending_off_a_full_pool_makes_no_cross_pool_booking() -> TestResult {
    let studio = Studio::with_three_hour_research_slots(&["S3"]).await?;
    let karthik = studio.person("Karthik Nair", Pool::Student).await?;
    let diya = studio.person("Diya Patel", Pool::Student).await?;
    book(&studio, karthik, Pool::Student, at(10, 0)).await?;

    let refused = book(&studio, diya, Pool::Student, at(10, 0)).await;

    assert!(matches!(
        refused,
        Err(BookingError::NoFreeSlice(Pool::Student))
    ));
    assert_eq!(loan_count(&studio).await?, 0);
    Ok(())
}

#[tokio::test]
async fn a_student_borrows_an_idle_research_share_and_pays_in_student_hours() -> TestResult {
    let studio = Studio::with_three_hour_research_slots(&["S3"]).await?;
    lend(&studio, Pool::Researcher).await?;
    let karthik = studio.person("Karthik Nair", Pool::Student).await?;
    let diya = studio.person("Diya Patel", Pool::Student).await?;
    book(&studio, karthik, Pool::Student, at(10, 0)).await?;

    let borrowed = book(&studio, diya, Pool::Student, at(10, 0)).await?;
    studio.move_to(at(10, 0));
    check_in(&studio, diya, Pool::Student, borrowed.id).await?;
    studio.move_to(at(12, 0));
    clock::apply_time_rules(&studio.desk(), studio.pool(), studio.now()).await?;

    assert_eq!(borrowed.pool, Pool::Student);
    assert_eq!(
        borrowed.slice.as_ref().map(ToString::to_string),
        Some("R1".to_owned())
    );
    assert_eq!(studio.state_of(borrowed.id).await?, "completed");
    assert_eq!(studio.grants.charged(borrowed.id), Some(Minutes::new(120)));
    let (borrower_pool, lender_pool, ended): (String, String, Option<OffsetDateTime>) =
        sqlx::query_as(
            "SELECT borrower_pool::text, lender_pool::text, ended_at
             FROM booking_loans WHERE booking_id = $1",
        )
        .bind(borrowed.id.as_uuid())
        .fetch_one(studio.pool())
        .await?;
    assert_eq!(
        (borrower_pool.as_str(), lender_pool.as_str(), ended),
        ("student", "researcher", Some(at(12, 0)))
    );
    assert_eq!(audited(&studio, borrowed.id, "started").await?, 1);
    assert_eq!(audited(&studio, borrowed.id, "ended").await?, 1);
    Ok(())
}

#[tokio::test]
async fn a_researcher_cannot_borrow_a_student_slice_too_small_for_a_research_job() -> TestResult {
    let studio = Studio::with_three_hour_research_slots(&["S3"]).await?;
    lend(&studio, Pool::Student).await?;
    let first = studio.person("Anil Rao", Pool::Researcher).await?;
    let second = studio.person("Bela Shah", Pool::Researcher).await?;
    let third = studio.person("Chitra Das", Pool::Researcher).await?;
    book(&studio, first, Pool::Researcher, at(11, 0)).await?;
    book(&studio, second, Pool::Researcher, at(11, 0)).await?;

    let refused = book(&studio, third, Pool::Researcher, at(11, 0)).await;

    assert!(matches!(
        refused,
        Err(BookingError::NoFreeSlice(Pool::Researcher))
    ));
    assert_eq!(loan_count(&studio).await?, 0);
    Ok(())
}

#[tokio::test]
async fn a_borrowed_job_stops_five_minutes_after_notice_and_the_owner_starts_on_time() -> TestResult
{
    let studio = Studio::with_three_hour_research_slots(&["S3"]).await?;
    let desk = studio.desk();
    lend(&studio, Pool::Researcher).await?;
    let karthik = studio.person("Karthik Nair", Pool::Student).await?;
    let diya = studio.person("Diya Patel", Pool::Student).await?;
    let anil = studio.person("Anil Rao", Pool::Researcher).await?;
    let bela = studio.person("Bela Shah", Pool::Researcher).await?;
    book(&studio, karthik, Pool::Student, at(10, 0)).await?;
    let borrowed = book(&studio, diya, Pool::Student, at(10, 0)).await?;
    book(&studio, anil, Pool::Researcher, at(11, 0)).await?;
    studio.move_to(at(10, 0));
    check_in(&studio, diya, Pool::Student, borrowed.id).await?;

    studio.move_to(at(10, 30));
    let owner = book(&studio, bela, Pool::Researcher, at(11, 0)).await?;
    let before_stop = {
        studio.move_to(at(10, 34));
        clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?
    };
    let still_running = running(&studio, borrowed.id).await?;
    studio.move_to(at(10, 35));
    let at_stop = clock::apply_time_rules(&desk, studio.pool(), studio.now()).await?;

    assert_eq!(
        owner.slice.as_ref().map(ToString::to_string),
        Some("R1".to_owned())
    );
    assert_eq!(slot_end(&studio, borrowed.id).await?, at(10, 35));
    assert_eq!(audited(&studio, borrowed.id, "notice").await?, 1);
    let (noticed, stops): (OffsetDateTime, OffsetDateTime) =
        sqlx::query_as("SELECT notice_at, stops_at FROM booking_loans WHERE booking_id = $1")
            .bind(borrowed.id.as_uuid())
            .fetch_one(studio.pool())
            .await?;
    assert_eq!((noticed, stops), (at(10, 30), at(10, 35)));
    assert_eq!((before_stop.completed, still_running), (0, true));
    assert_eq!(at_stop.completed, 1);
    assert!(!running(&studio, borrowed.id).await?);
    assert_eq!(studio.state_of(borrowed.id).await?, "completed");
    assert_eq!(studio.grants.charged(borrowed.id), Some(Minutes::new(35)));
    assert_eq!(audited(&studio, borrowed.id, "ended").await?, 1);

    studio.move_to(at(11, 0));
    let started = check_in(&studio, bela, Pool::Researcher, owner.id).await?;
    assert!(matches!(
        started,
        Stage::Active(_, session) if session.started_at == Some(at(11, 0))
    ));
    assert!(running(&studio, owner.id).await?);
    Ok(())
}

#[tokio::test]
async fn a_borrower_who_has_not_started_is_cancelled_when_the_owner_needs_the_slice() -> TestResult
{
    let studio = Studio::with_three_hour_research_slots(&["S3"]).await?;
    lend(&studio, Pool::Researcher).await?;
    let karthik = studio.person("Karthik Nair", Pool::Student).await?;
    let diya = studio.person("Diya Patel", Pool::Student).await?;
    let anil = studio.person("Anil Rao", Pool::Researcher).await?;
    let bela = studio.person("Bela Shah", Pool::Researcher).await?;
    book(&studio, karthik, Pool::Student, at(10, 0)).await?;
    let borrowed = book(&studio, diya, Pool::Student, at(10, 0)).await?;
    book(&studio, anil, Pool::Researcher, at(11, 0)).await?;

    let owner = book(&studio, bela, Pool::Researcher, at(11, 0)).await?;

    assert_eq!(
        owner.slice.as_ref().map(ToString::to_string),
        Some("R1".to_owned())
    );
    assert_eq!(studio.state_of(borrowed.id).await?, "cancelled");
    assert_eq!(audited(&studio, borrowed.id, "ended").await?, 1);
    Ok(())
}

#[tokio::test]
async fn an_owner_booking_starting_inside_five_minutes_cannot_take_a_loan_back() -> TestResult {
    let studio = Studio::with_three_hour_research_slots(&["S3"]).await?;
    lend(&studio, Pool::Researcher).await?;
    let karthik = studio.person("Karthik Nair", Pool::Student).await?;
    let diya = studio.person("Diya Patel", Pool::Student).await?;
    let anil = studio.person("Anil Rao", Pool::Researcher).await?;
    let bela = studio.person("Bela Shah", Pool::Researcher).await?;
    book(&studio, karthik, Pool::Student, at(10, 0)).await?;
    let borrowed = book(&studio, diya, Pool::Student, at(10, 0)).await?;
    book(&studio, anil, Pool::Researcher, at(11, 0)).await?;

    studio.move_to(at(10, 56));
    let refused = book(&studio, bela, Pool::Researcher, at(11, 0)).await;

    assert!(matches!(
        refused,
        Err(BookingError::NoFreeSlice(Pool::Researcher))
    ));
    assert_eq!(studio.state_of(borrowed.id).await?, "confirmed");
    assert_eq!(audited(&studio, borrowed.id, "notice").await?, 0);
    Ok(())
}

#[tokio::test]
async fn an_admin_switches_lending_and_sees_every_loan() -> TestResult {
    let studio = Studio::with_three_hour_research_slots(&["S3"]).await?;
    let operator = admin(studio.person("Operator", Pool::Student).await?);
    let karthik = studio.person("Karthik Nair", Pool::Student).await?;
    let diya = student(studio.person("Diya Patel", Pool::Student).await?);
    book(&studio, karthik, Pool::Student, at(10, 0)).await?;
    let slot = json!({ "starts_at": at(10, 0).format(&Rfc3339)? });

    let (_, before) = studio
        .send(&diya, Method::GET, "/student/board", None)
        .await?;
    let (switched, lending) = studio
        .send(
            &operator,
            Method::PUT,
            "/allocation/lending/researcher",
            Some(json!({ "enabled": true })),
        )
        .await?;
    let (_, after) = studio
        .send(&diya, Method::GET, "/student/board", None)
        .await?;
    let (booked, booking) = studio
        .send(&diya, Method::POST, "/student/bookings", Some(slot))
        .await?;
    let (_, board) = studio
        .send(&operator, Method::GET, "/allocation", None)
        .await?;

    assert_eq!(switched, StatusCode::OK);
    assert_eq!(
        lending,
        json!({ "student_lends": false, "researcher_lends": true })
    );
    assert_eq!(before["borrow_from"], json!(null));
    assert_eq!(after["borrow_from"], "researcher");
    assert!(slot_borrowable(&after, at(10, 0))?);
    assert!(!slot_borrowable(&before, at(10, 0))?);
    assert_eq!(booked, StatusCode::CREATED);
    assert_eq!(booking["loan"]["lender_pool"], "researcher");
    assert_eq!(board["lending"], lending);
    assert_eq!(board["loans"][0]["borrower_name"], "Diya Patel");
    assert_eq!(board["loans"][0]["slice_id"], "R1");
    assert_eq!(board["loans"][0]["lender_pool"], "researcher");
    let switch_audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE path = '/booking/lending/researcher/on'",
    )
    .fetch_one(studio.pool())
    .await?;
    assert_eq!(switch_audit, 1);
    Ok(())
}
