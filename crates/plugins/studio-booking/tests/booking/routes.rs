use std::collections::BTreeMap;
use std::error::Error;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_booking::domain::names::{BookingId, Pool};
use studio_booking::{Booking, clock, reconcile, service};
use studio_compute::labels::Labels;
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::WorkloadPhase;
use studio_plugin::Plugin;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::support::{SESSIONS, Studio, TestResult, admin, at, researcher};

fn instant(value: &Value) -> Result<OffsetDateTime, Box<dyn Error>> {
    Ok(OffsetDateTime::parse(
        value.as_str().ok_or("not a time")?,
        &Rfc3339,
    )?)
}

fn text(value: &Value) -> Result<String, Box<dyn Error>> {
    Ok(value.as_str().ok_or("not text")?.to_owned())
}

fn slot_status(board: &Value, starts_at: OffsetDateTime) -> Result<String, Box<dyn Error>> {
    for slot in board["days"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|day| day["slots"].as_array().into_iter().flatten())
    {
        if instant(&slot["starts_at"])? == starts_at {
            return Ok(slot["status"].as_str().unwrap_or_default().to_owned());
        }
    }
    Err("the board has no such slot".into())
}

#[tokio::test]
async fn a_researcher_books_a_free_slot_from_the_board_and_sees_it_as_theirs() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let diya = researcher(studio.person("Diya Patel", Pool::Researcher).await?);

    let (_, before) = studio
        .send(&diya, Method::GET, "/researcher/board", None)
        .await?;
    let (status, booked) = studio
        .send(
            &diya,
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;
    let (_, after) = studio
        .send(&diya, Method::GET, "/researcher/board", None)
        .await?;

    assert_eq!(slot_status(&before, at(8, 0))?, "in_progress");
    assert_eq!(slot_status(&before, at(12, 0))?, "free");
    assert_eq!(before["available_minutes"], 600);
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(booked["slice_id"], "R1");
    assert_eq!(booked["state"], "confirmed");
    assert_eq!(instant(&booked["check_in_closes_at"])?, at(12, 15));
    assert_eq!(slot_status(&after, at(12, 0))?, "yours");
    assert_eq!(after["available_minutes"], 360);
    assert_eq!(after["bookings"][0]["id"], booked["id"]);
    Ok(())
}

#[tokio::test]
async fn a_full_slot_is_refused_with_the_way_forward() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let diya = researcher(studio.person("Diya Patel", Pool::Researcher).await?);
    let karthik = researcher(studio.person("Karthik Nair", Pool::Researcher).await?);
    let meera = researcher(studio.person("Meera Iyer", Pool::Researcher).await?);
    let body = json!({ "starts_at": at(12, 0).format(&Rfc3339)? });
    for holder in [&diya, &meera] {
        studio
            .send(
                holder,
                Method::POST,
                "/researcher/bookings",
                Some(body.clone()),
            )
            .await?;
    }

    let (status, refusal) = studio
        .send(&karthik, Method::POST, "/researcher/bookings", Some(body))
        .await?;
    let (_, board) = studio
        .send(&karthik, Method::GET, "/researcher/board", None)
        .await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refusal["code"], "slot_full");
    assert_eq!(
        refusal["message"],
        "Every researcher GPU share is booked at that time. Pick another booking time, or join the waiting list to get a booking if someone cancels."
    );
    assert_eq!(slot_status(&board, at(12, 0))?, "full");
    Ok(())
}

#[tokio::test]
async fn nobody_can_act_on_another_persons_booking() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let diya = researcher(studio.person("Diya Patel", Pool::Researcher).await?);
    let karthik = researcher(studio.person("Karthik Nair", Pool::Researcher).await?);
    let (_, booked) = studio
        .send(
            &diya,
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;
    let id = booked["id"].as_str().ok_or("no booking id")?;

    let (status, refusal) = studio
        .send(
            &karthik,
            Method::POST,
            &format!("/researcher/bookings/{id}/cancel"),
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(refusal["code"], "booking_not_found");
    Ok(())
}

#[tokio::test]
async fn a_researcher_books_a_four_hour_session_on_their_own_pool() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let rao = researcher(studio.person("Vikram Rao", Pool::Researcher).await?);

    let (status, booked) = studio
        .send(
            &rao,
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;
    let (_, board) = studio
        .send(&rao, Method::GET, "/researcher/board", None)
        .await?;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(booked["slice_id"], "R1");
    assert_eq!(instant(&booked["ends_at"])?, at(16, 0));
    assert_eq!(board["slot_minutes"], 240);
    let slices: Vec<&str> = board["slices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|slice| slice["id"].as_str())
        .collect();
    assert_eq!(slices, ["R1", "R2"]);
    Ok(())
}

#[tokio::test]
async fn the_allocation_board_lists_configured_slices_before_the_first_check() -> TestResult {
    let studio = Studio::new(&["S3", "S4"], 2).await?;
    let lab_admin = admin(studio.person("Lab Admin", Pool::Researcher).await?);
    sqlx::query("UPDATE booking_slices SET in_service = false")
        .execute(studio.pool())
        .await?;

    let (status, board) = studio
        .send(&lab_admin, Method::GET, "/allocation", None)
        .await?;

    assert_eq!(status, StatusCode::OK);
    let slices: Vec<(&str, bool)> = board["slices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|slice| Some((slice["id"].as_str()?, slice["checked"].as_bool()?)))
        .collect();
    assert_eq!(
        slices,
        [
            ("T0", false),
            ("S3", false),
            ("S4", false),
            ("R1", false),
            ("R2", false)
        ]
    );
    assert_eq!(board["last_reconciled_at"], Value::Null);
    assert_eq!(board["unread_namespaces"], json!([]));
    Ok(())
}

#[tokio::test]
async fn the_allocation_board_names_namespaces_the_check_could_not_read() -> TestResult {
    let studio = Studio::reconciling_also("reva-inference").await?;
    let lab_admin = admin(studio.person("Lab Admin", Pool::Researcher).await?);
    reconcile::reconcile(&studio.desk(), studio.pool(), studio.now()).await?;

    let (_, board) = studio
        .send(&lab_admin, Method::GET, "/allocation", None)
        .await?;

    assert_eq!(board["unread_namespaces"][0]["namespace"], "reva-inference");
    assert_eq!(board["slices"][0]["checked"], true);
    Ok(())
}

#[tokio::test]
async fn the_allocation_board_names_who_holds_each_slice_and_the_drift() -> TestResult {
    let studio = Studio::new(&["S3", "S4"], 1).await?;
    let lab_admin = admin(studio.person("Lab Admin", Pool::Researcher).await?);
    let diya = researcher(studio.person("Diya Patel", Pool::Researcher).await?);
    let (_, booked) = studio
        .send(
            &diya,
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;
    let id = booked["id"].as_str().ok_or("no booking id")?;
    studio.move_to(at(12, 2));
    studio
        .send(
            &diya,
            Method::POST,
            &format!("/researcher/bookings/{id}/check-in"),
            None,
        )
        .await?;
    reconcile::reconcile(&studio.desk(), studio.pool(), studio.now()).await?;

    let (status, board) = studio
        .send(&lab_admin, Method::GET, "/allocation", None)
        .await?;

    assert_eq!(status, StatusCode::OK);
    let card = |id: &str| {
        board["slices"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|slice| slice["id"] == id)
            .cloned()
            .ok_or("no such card")
    };
    let r1 = card("R1")?;
    assert_eq!(r1["holding"]["holder_name"], "Diya Patel");
    assert_eq!(r1["holding"]["state"], "active");
    assert_eq!(card("S3")?["drift"], true);
    assert_eq!(board["drift"][0]["kind"], "unadvertised_slices");
    assert_eq!(board["bookings"][0]["holder_name"], "Diya Patel");
    assert_eq!(instant(&board["last_reconciled_at"])?, at(12, 2));
    Ok(())
}

#[tokio::test]
async fn an_admin_stop_ends_the_session_and_charges_the_minutes_held() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let lab_admin = admin(studio.person("Lab Admin", Pool::Researcher).await?);
    let diya = researcher(studio.person("Diya Patel", Pool::Researcher).await?);
    let (_, booked) = studio
        .send(
            &diya,
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;
    let id = booked["id"].as_str().ok_or("no booking id")?;
    studio.move_to(at(12, 0));
    studio
        .send(
            &diya,
            Method::POST,
            &format!("/researcher/bookings/{id}/check-in"),
            None,
        )
        .await?;
    studio.move_to(at(12, 40));

    let (status, stopped) = studio
        .send(
            &lab_admin,
            Method::POST,
            &format!("/allocation/bookings/{id}/release"),
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(stopped["state"], "completed");
    assert_eq!(stopped["minutes_held"], 40);
    assert_eq!(studio.compute.deletions().len(), 1);
    Ok(())
}

#[tokio::test]
async fn the_time_rules_button_queues_one_run_per_minute_and_the_run_releases_no_shows()
-> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let lab_admin = admin(studio.person("Lab Admin", Pool::Researcher).await?);
    let karthik = researcher(studio.person("Karthik Nair", Pool::Researcher).await?);
    let (_, booked) = studio
        .send(
            &karthik,
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;
    studio.move_to(at(12, 16));

    let (first, _) = studio
        .send(&lab_admin, Method::POST, "/allocation/time-rules", None)
        .await?;
    let (second, _) = studio
        .send(&lab_admin, Method::POST, "/allocation/time-rules", None)
        .await?;
    let queued: i64 =
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'booking.apply_time_rules'")
            .fetch_one(studio.pool())
            .await?;
    let handler = Booking::new(studio.desk())
        .jobs()
        .into_iter()
        .find(|handler| handler.kind() == "booking.apply_time_rules")
        .ok_or("the time rules job is not registered")?;
    handler.run(json!({}), studio.plugin_state()).await?;
    let id = booked["id"].as_str().ok_or("no booking id")?;
    let state: String =
        sqlx::query_scalar("SELECT state::text FROM booking_bookings WHERE id = $1::uuid")
            .bind(id)
            .fetch_one(studio.pool())
            .await?;

    assert_eq!(
        (first, second),
        (StatusCode::ACCEPTED, StatusCode::ACCEPTED)
    );
    assert_eq!(queued, 1);
    assert_eq!(state, "released");
    Ok(())
}

#[tokio::test]
async fn a_closed_session_stays_closed_until_the_holder_starts_it_again() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let diya = researcher(studio.person("Diya Patel", Pool::Researcher).await?);
    let (_, booked) = studio
        .send(
            &diya,
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;
    let id = booked["id"].as_str().ok_or("no booking id")?;
    let start_again = format!("/researcher/bookings/{id}/start-session");
    let (early, _) = studio.send(&diya, Method::POST, &start_again, None).await?;
    assert_eq!(early, StatusCode::CONFLICT);
    studio.move_to(at(12, 0));
    studio
        .send(
            &diya,
            Method::POST,
            &format!("/researcher/bookings/{id}/check-in"),
            None,
        )
        .await?;
    let namespace = Namespace::new(SESSIONS)?;
    let every = Labels::new();
    let sessions = || studio.compute.list_workloads(&namespace, &every);
    let session = sessions().await?.pop().ok_or("no session started")?;
    service::close_session(
        studio.pool(),
        studio.compute.as_ref(),
        &studio.settings.sessions,
        BookingId::from_uuid(id.parse()?),
        studio.now(),
    )
    .await?;
    studio.move_to(at(12, 5));

    clock::apply_time_rules(&studio.desk(), studio.pool(), studio.now()).await?;
    assert_eq!(sessions().await?.len(), 0);
    let (status, booking) = studio.send(&diya, Method::POST, &start_again, None).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(booking["state"], "active");
    let names: Vec<WorkloadName> = sessions()
        .await?
        .into_iter()
        .map(|workload| workload.spec.name)
        .collect();
    assert_eq!(names, [session.spec.name]);
    Ok(())
}

#[tokio::test]
async fn a_session_waiting_for_a_gpu_share_says_it_is_not_charged() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    studio
        .compute
        .start_new_workloads_as(WorkloadPhase::Pending);
    let diya = researcher(studio.person("Diya Patel", Pool::Researcher).await?);
    let (_, booked) = studio
        .send(
            &diya,
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;
    let id = booked["id"].as_str().ok_or("no booking id")?;
    studio.move_to(at(12, 0));

    let (_, checked_in) = studio
        .send(
            &diya,
            Method::POST,
            &format!("/researcher/bookings/{id}/check-in"),
            None,
        )
        .await?;

    assert_eq!(checked_in["session_started_at"], Value::Null);
    assert_eq!(
        checked_in["session_note"],
        "Your session starts as soon as a GPU share is free. You are not charged until it is running."
    );
    Ok(())
}

#[tokio::test]
async fn students_no_longer_book_gpu_time() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let diya = researcher(studio.person("Diya Patel", Pool::Researcher).await?);

    let (status, _) = studio
        .send(&diya, Method::GET, "/student/board", None)
        .await?;
    let declared: Vec<&str> = Booking::new(studio.desk())
        .permissions()
        .iter()
        .map(|permission| permission.name())
        .collect();

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        declared,
        [
            "booking.book_card",
            "booking.book_lab_card",
            "booking.book_researcher_slice",
            "booking.manage",
            "booking.queue_job",
            "booking.see_sizes"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_confirmed_booking_tells_the_holder_when_their_share_is_theirs() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    let user = studio.person("Diya Patel", Pool::Researcher).await?;
    let diya = researcher(user);

    let (status, booked) = studio
        .send(
            &diya,
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;

    assert_eq!(status, StatusCode::CREATED);
    let told = studio.told().await?;
    assert_eq!(
        told.iter()
            .map(|request| (request.recipient, request.topic, request.reference.clone()))
            .collect::<Vec<_>>(),
        [(user, "booking.confirmed", text(&booked["id"])?)]
    );
    assert_eq!(
        told.first().map(|request| request.facts.clone()),
        Some(BTreeMap::from([
            ("share", "R1".to_owned()),
            ("starts", "3 Dec 2026, 12:00 IST".to_owned()),
            ("ends", "3 Dec 2026, 16:00 IST".to_owned()),
        ]))
    );
    Ok(())
}

#[tokio::test]
async fn anyone_asking_for_hours_sees_only_the_share_sizes_that_can_be_booked() -> TestResult {
    let studio = Studio::new(&["S3"], 2).await?;
    let asker = studio_plugin::Caller::new(
        studio.person("Asker", Pool::Researcher).await?,
        [studio_booking::SEE_SIZES],
    );
    sqlx::query("UPDATE booking_slices SET in_service = true, bookable = false, size_gb = 24")
        .execute(studio.pool())
        .await?;
    sqlx::query("UPDATE booking_slices SET bookable = true, size_gb = 48 WHERE id = 'S3'")
        .execute(studio.pool())
        .await?;

    let (status, sizes) = studio.send(&asker, Method::GET, "/sizes", None).await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(sizes, json!({ "sizes_gb": [48] }));
    Ok(())
}

#[tokio::test]
async fn a_slice_no_longer_configured_is_neither_listed_nor_booked() -> TestResult {
    let studio = Studio::with_student_slices(&["S3"]).await?;
    sqlx::query(
        "INSERT INTO booking_slices (id, node, gpu_index, mig_instance, size_gb, pool, resource, purpose, bookable, in_service, created_at, updated_at)
         SELECT 'R0', node, gpu_index, mig_instance, size_gb, pool, resource, purpose, bookable, true, created_at, updated_at
         FROM booking_slices WHERE id = 'R1'",
    )
    .execute(studio.pool())
    .await?;
    let diya = researcher(studio.person("Diya Patel", Pool::Researcher).await?);

    let (_, board) = studio
        .send(&diya, Method::GET, "/researcher/board", None)
        .await?;
    let (status, booked) = studio
        .send(
            &diya,
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;

    let listed: Vec<&str> = board["slices"]
        .as_array()
        .ok_or("the board has no slices")?
        .iter()
        .filter_map(|slice| slice["id"].as_str())
        .collect();
    assert!(!listed.contains(&"R0"), "{listed:?}");
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(booked["slice_id"], "R1");
    Ok(())
}
