use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_booking::aidaptiv::{self, Standing};
use studio_booking::clock;
use studio_booking::domain::names::Pool;
use studio_compute::finetune::SessionPod;
use studio_plugin::UserId;
use time::format_description::well_known::Rfc3339;

use crate::support::{Studio, TestResult, at, researcher};

const CONNECT: &str = "ssh -p 32222 priya@10.37.0.16";

async fn priya(studio: &Studio) -> Result<UserId, Box<dyn std::error::Error>> {
    let priya = studio.person("Priya Rao", Pool::Researcher).await?;
    studio
        .accounts()?
        .with_cluster_access(priya, "priya", "u-priya1");
    Ok(priya)
}

async fn book_aidaptiv(
    studio: &Studio,
    holder: UserId,
) -> Result<(StatusCode, Value), Box<dyn std::error::Error>> {
    studio
        .send(
            &researcher(holder),
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)?, "kind": "aidaptiv" })),
        )
        .await
}

async fn act(
    studio: &Studio,
    holder: UserId,
    booking: &Value,
    action: &str,
) -> Result<(StatusCode, Value), Box<dyn std::error::Error>> {
    let id = booking["id"].as_str().ok_or("the booking has no id")?;
    studio
        .send(
            &researcher(holder),
            Method::POST,
            &format!("/researcher/bookings/{id}/{action}"),
            None,
        )
        .await
}

async fn board(studio: &Studio, holder: UserId) -> Result<Value, Box<dyn std::error::Error>> {
    let (status, board) = studio
        .send(&researcher(holder), Method::GET, "/researcher/board", None)
        .await?;
    if status == StatusCode::OK {
        Ok(board)
    } else {
        Err(format!("the board answered {status}: {board}").into())
    }
}

fn taken(name: &str, slot: &str) -> SessionPod {
    SessionPod {
        name: name.to_owned(),
        claims: vec![slot.to_owned()],
        finished: false,
        stopping: false,
    }
}

#[tokio::test]
async fn a_researcher_with_cluster_access_sees_the_free_sessions_and_books_one() -> TestResult {
    let studio = Studio::with_aidaptiv().await?;
    let holder = priya(&studio).await?;
    studio
        .space()?
        .add_pod(taken("aidaptiv-ravi", "finetune-offload-slot-1"));

    let before = board(&studio, holder).await?;
    let (status, booked) = book_aidaptiv(&studio, holder).await?;

    assert_eq!(
        before["aidaptiv"],
        json!({ "free": 3, "total": 4, "can_book": true, "note": null })
    );
    assert_eq!(status, StatusCode::CREATED, "{booked}");
    assert_eq!(booked["kind"], "aidaptiv");
    assert_eq!(booked["connect_command"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn checking_in_starts_the_session_from_the_template_and_the_end_of_the_booking_stops_it()
-> TestResult {
    let studio = Studio::with_aidaptiv().await?;
    let holder = priya(&studio).await?;
    studio
        .space()?
        .add_pod(taken("aidaptiv-ravi", "finetune-offload-slot-1"));
    let (_, booked) = book_aidaptiv(&studio, holder).await?;
    studio.move_to(at(12, 5));

    let (status, active) = act(&studio, holder, &booked, "check-in").await?;

    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["state"], "active");
    let started = studio.space()?.started();
    let [(name, manifest)] = started.as_slice() else {
        return Err(format!("expected one started session, saw {started:?}").into());
    };
    assert_eq!(name, "aidaptiv-priya");
    assert!(manifest.contains("name: aidaptiv-priya\n"), "{manifest}");
    assert!(manifest.contains("claimName: finetune-home-u-priya1\n"));
    assert!(manifest.contains("claimName: finetune-offload-slot-2\n"));
    assert!(manifest.contains("activeDeadlineSeconds: 7200\n"));
    let homes = studio.space()?.homes();
    assert_eq!(homes.len(), 1);
    assert_eq!(homes[0].name, "finetune-home-u-priya1");
    assert_eq!(homes[0].size, "50Gi");
    assert_eq!(homes[0].storage_class, "longhorn");
    let during = board(&studio, holder).await?;
    assert_eq!(during["bookings"][0]["connect_command"], CONNECT);
    assert!(during["bookings"][0]["session_started_at"].is_string());
    assert_eq!(during["aidaptiv"]["free"], 2);

    studio.move_to(at(16, 0));
    let run = clock::apply_time_rules(&studio.desk(), studio.pool(), studio.now()).await?;

    assert_eq!(run.completed, 1);
    assert_eq!(studio.space()?.stopped(), ["aidaptiv-priya"]);
    let after = board(&studio, holder).await?;
    assert_eq!(after["bookings"][0]["state"], "completed");
    assert_eq!(after["bookings"][0]["connect_command"], Value::Null);
    assert_eq!(after["aidaptiv"]["free"], 3);
    Ok(())
}

#[tokio::test]
async fn an_existing_home_folder_is_reused_and_ending_early_stops_the_session_at_once() -> TestResult
{
    let studio = Studio::with_aidaptiv().await?;
    let holder = priya(&studio).await?;
    studio.space()?.add_claim("finetune-home-u-priya1");
    let (_, booked) = book_aidaptiv(&studio, holder).await?;
    studio.move_to(at(12, 5));
    act(&studio, holder, &booked, "check-in").await?;

    let (status, ended) = act(&studio, holder, &booked, "release").await?;

    assert_eq!(status, StatusCode::OK, "{ended}");
    assert_eq!(studio.space()?.homes(), []);
    assert_eq!(studio.space()?.stopped(), ["aidaptiv-priya"]);
    assert_eq!(ended["connect_command"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn when_every_session_is_taken_the_booking_says_so_and_starts_once_one_frees_up() -> TestResult
{
    let studio = Studio::with_aidaptiv().await?;
    let holder = priya(&studio).await?;
    for (user, slot) in [("a", 1), ("b", 2), ("c", 3), ("d", 4)] {
        studio.space()?.add_pod(taken(
            &format!("aidaptiv-{user}"),
            &format!("finetune-offload-slot-{slot}"),
        ));
    }
    let (_, booked) = book_aidaptiv(&studio, holder).await?;
    studio.move_to(at(12, 5));

    act(&studio, holder, &booked, "check-in").await?;
    let waiting = board(&studio, holder).await?;

    assert_eq!(waiting["aidaptiv"]["free"], 0);
    assert_eq!(waiting["bookings"][0]["state"], "active");
    assert_eq!(waiting["bookings"][0]["session_started_at"], Value::Null);
    assert_eq!(
        waiting["bookings"][0]["session_note"],
        "All 4 aiDAPTIV sessions are in use. Yours starts as soon as one ends, while your booking lasts."
    );
    assert_eq!(studio.space()?.started(), []);

    studio.space()?.finish_pod("aidaptiv-c");
    studio.move_to(at(12, 6));
    let run = clock::apply_time_rules(&studio.desk(), studio.pool(), studio.now()).await?;
    let running = board(&studio, holder).await?;

    assert_eq!(run.sessions_started, 1);
    assert_eq!(running["bookings"][0]["session_note"], Value::Null);
    assert_eq!(running["bookings"][0]["connect_command"], CONNECT);
    let started = studio.space()?.started();
    assert!(started[0].1.contains("finetune-offload-slot-3"));
    Ok(())
}

#[tokio::test]
async fn a_session_started_outside_the_booking_is_left_alone() -> TestResult {
    let studio = Studio::with_aidaptiv().await?;
    let holder = priya(&studio).await?;
    studio
        .space()?
        .add_pod(taken("aidaptiv-priya", "finetune-offload-slot-4"));
    let (_, booked) = book_aidaptiv(&studio, holder).await?;
    studio.move_to(at(12, 5));

    act(&studio, holder, &booked, "check-in").await?;
    studio.move_to(at(16, 0));
    clock::apply_time_rules(&studio.desk(), studio.pool(), studio.now()).await?;

    assert_eq!(studio.space()?.started(), []);
    assert_eq!(studio.space()?.stopped(), Vec::<String>::new());
    Ok(())
}

#[tokio::test]
async fn people_without_cluster_access_see_why_and_cannot_choose_it() -> TestResult {
    let studio = Studio::with_aidaptiv().await?;
    let holder = studio.person("Kiran Shah", Pool::Researcher).await?;
    studio.accounts()?.set(holder, Standing::NoClusterAccess);

    let shown = board(&studio, holder).await?;
    let (status, refused) = book_aidaptiv(&studio, holder).await?;

    assert_eq!(shown["aidaptiv"]["can_book"], false);
    assert!(
        shown["aidaptiv"]["note"]
            .as_str()
            .unwrap_or_default()
            .contains("cluster access"),
        "{shown}"
    );
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(refused["code"], "no_cluster_access");
    Ok(())
}

#[tokio::test]
async fn students_never_see_aidaptiv() -> TestResult {
    let studio = Studio::with_aidaptiv().await?;
    let student = studio.person("Asha N", Pool::Researcher).await?;

    let shown = board(&studio, student).await?;
    let (status, refused) = book_aidaptiv(&studio, student).await?;

    assert_eq!(shown["aidaptiv"], Value::Null);
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(refused["code"], "aidaptiv_off");
    Ok(())
}

#[tokio::test]
async fn the_features_switch_and_the_studio_setting_both_keep_it_hidden() -> TestResult {
    let studio = Studio::with_aidaptiv().await?;
    let holder = priya(&studio).await?;
    studio
        .features
        .set(&aidaptiv::SWITCH, &Value::Bool(false))?;

    let switched_off = board(&studio, holder).await?;
    let (status, _) = book_aidaptiv(&studio, holder).await?;

    assert_eq!(switched_off["aidaptiv"], Value::Null);
    assert_eq!(status, StatusCode::FORBIDDEN);

    let plain = Studio::with_student_slices(&["S3"]).await?;
    let someone = plain.person("Priya Rao", Pool::Researcher).await?;
    plain.features.set(&aidaptiv::SWITCH, &Value::Bool(true))?;
    assert_eq!(board(&plain, someone).await?["aidaptiv"], Value::Null);
    assert_eq!(aidaptiv::SWITCH.default_value(), Value::Bool(false));
    Ok(())
}

#[tokio::test]
async fn an_ordinary_booking_still_starts_an_ordinary_session() -> TestResult {
    let studio = Studio::with_aidaptiv().await?;
    let holder = priya(&studio).await?;
    let (_, booked) = studio
        .send(
            &researcher(holder),
            Method::POST,
            "/researcher/bookings",
            Some(json!({ "starts_at": at(12, 0).format(&Rfc3339)? })),
        )
        .await?;
    studio.move_to(at(12, 5));

    let (_, active) = act(&studio, holder, &booked, "check-in").await?;

    assert_eq!(active["kind"], "gpu");
    assert_eq!(studio.space()?.started(), []);
    assert!(active["session_started_at"].is_string());
    Ok(())
}
