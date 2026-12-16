use std::collections::HashSet;
use std::error::Error;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Json;
use axum::Router;
use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};
use studio_load::accounts::{self, Account};
use studio_load::drill::{self, DrillReport};
use tokio::net::TcpListener;

type TestResult = Result<(), Box<dyn Error>>;

const PASSWORD: &str = "synthetic password for every generated account";
const NINE: &str = "2027-01-11T09:00:00Z";
const TEN: &str = "2027-01-11T10:00:00Z";

#[derive(Clone, Default)]
struct Fake {
    state: Arc<Mutex<Book>>,
}

#[derive(Default)]
struct Book {
    seats: usize,
    reservations: Vec<Value>,
    busy_once: HashSet<String>,
    cancelled: usize,
    autosaves: usize,
    checks: usize,
    one_share: bool,
    broken: bool,
    labs_allowed: Option<usize>,
}

impl Fake {
    fn with<T>(&self, change: impl FnOnce(&mut Book) -> T) -> T {
        change(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn user(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|cookie| cookie.strip_prefix("__Host-studio_session=session-of-"))
        .map(str::to_owned)
}

fn problem(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "code": code, "message": code }))).into_response()
}

async fn sign_in(Json(body): Json<Value>) -> Response {
    if body["password"] != PASSWORD {
        return problem(StatusCode::UNAUTHORIZED, "wrong_credentials");
    }
    let cookie = format!(
        "__Host-studio_session=session-of-{}; Path=/; Secure; HttpOnly",
        body["username"].as_str().unwrap_or_default()
    );
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response()
}

async fn ask(State(fake): State<Fake>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let Some(user) = user(&headers) else {
        return problem(StatusCode::UNAUTHORIZED, "sign_in_required");
    };
    if body["action"] == "check" {
        fake.with(|book| book.checks += 1);
    }
    if fake.with(|book| book.busy_once.insert(user)) {
        return Json(json!({ "state": "busy", "position": 4 })).into_response();
    }
    Json(json!({ "state": "answered", "help": "full", "answer": "ok", "suggestion": null }))
        .into_response()
}

async fn practice(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let Some(user) = user(&headers) else {
        return problem(StatusCode::UNAUTHORIZED, "sign_in_required");
    };
    fake.with(|book| {
        if book.broken {
            return problem(StatusCode::INTERNAL_SERVER_ERROR, "planner_failed");
        }
        let taken = book
            .reservations
            .iter()
            .filter(|r| r["kind"] == "practice" && r["state"] == "confirmed")
            .count();
        if book
            .reservations
            .iter()
            .any(|r| r["userId"] == user.as_str() && r["state"] == "confirmed")
        {
            return problem(StatusCode::CONFLICT, "practice_limit");
        }
        if taken >= book.seats {
            return problem(StatusCode::CONFLICT, "calendar_conflict");
        }
        let reservation = json!({
            "id": format!("practice-{}", book.reservations.len()),
            "kind": "practice", "state": "confirmed", "userId": user,
            "startsAt": body["startsAt"], "endsAt": TEN,
        });
        book.reservations.push(reservation.clone());
        Json(reservation).into_response()
    })
}

async fn book_lab(State(fake): State<Fake>, Json(body): Json<Value>) -> Response {
    fake.with(|book| {
        let labs = book
            .reservations
            .iter()
            .filter(|r| r["kind"] == "lab")
            .count();
        if book.labs_allowed.is_some_and(|allowed| labs >= allowed) {
            return problem(StatusCode::CONFLICT, "calendar_conflict");
        }
        let reservation = json!({
            "id": format!("lab-{}", book.reservations.len()),
            "kind": "lab", "state": "confirmed", "userId": null,
            "startsAt": body["startsAt"], "endsAt": TEN,
        });
        book.reservations.push(reservation.clone());
        Json(json!({ "reservations": [reservation], "groups": 2 })).into_response()
    })
}

async fn calendar(State(fake): State<Fake>) -> Response {
    fake.with(|book| Json(book.reservations.clone()).into_response())
}

async fn turns(State(fake): State<Fake>, UrlPath(id): UrlPath<String>) -> Response {
    fake.with(|book| {
        let Some(reservation) = book.reservations.iter().find(|r| r["id"] == id.as_str()) else {
            return problem(StatusCode::NOT_FOUND, "not_found");
        };
        let share = if book.one_share {
            "gpu-0/0".to_owned()
        } else {
            format!("share-{id}")
        };
        let user = reservation["userId"].clone();
        let starts = reservation["startsAt"].clone();
        Json(json!([{
            "id": format!("turn-{id}"), "reservationId": id, "group": null, "experimentId": null,
            "userId": user, "shareId": share, "slot": 0,
            "startsAt": starts, "endsAt": TEN, "state": "planned"
        }]))
        .into_response()
    })
}

async fn cancel(State(fake): State<Fake>, UrlPath(id): UrlPath<String>) -> Response {
    fake.with(|book| {
        book.cancelled += 1;
        for reservation in &mut book.reservations {
            if reservation["id"] == id.as_str() {
                reservation["state"] = json!("cancelled");
            }
        }
    });
    Json(json!({})).into_response()
}

async fn autosave(State(fake): State<Fake>) -> Response {
    fake.with(|book| book.autosaves += 1);
    (StatusCode::CREATED, Json(json!({ "id": "v" }))).into_response()
}

async fn ok() -> Response {
    Json(json!({})).into_response()
}

fn app(fake: Fake) -> Router {
    Router::new()
        .route("/api/auth/local/sign-in", post(sign_in))
        .route("/api/chat/notebook-ai/ask", post(ask))
        .route("/api/planner/requests", post(practice))
        .route("/api/planner/preview", post(ok))
        .route("/api/planner/labs", post(book_lab))
        .route("/api/planner/calendar", get(calendar))
        .route("/api/planner/reservations/{id}/turns", get(turns))
        .route("/api/planner/reservations/{id}/cancel", post(cancel))
        .route("/api/notebooks/labs/{lab}", get(ok))
        .route("/api/notebooks/labs/{lab}/start", post(ok))
        .route("/api/notebooks/labs/{lab}/stop", post(ok))
        .route("/api/notebooks/labs/{lab}/versions", post(autosave))
        .with_state(fake)
}

async fn serve(fake: Fake) -> Result<String, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(async move { axum::serve(listener, app(fake)).await });
    Ok(format!("http://{address}"))
}

fn generated(prefix: &str, count: usize) -> Result<Vec<Account>, Box<dyn Error>> {
    let text = (1..=count)
        .map(|n| {
            format!("[[account]]\nusername = \"{prefix}-{n:03}\"\npassword = \"{PASSWORD}\"\n")
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(accounts::parse_all(&text, Path::new("accounts.toml"))?)
}

fn measure(report: &DrillReport, name: &str) -> Option<f64> {
    report.measures.get(name).copied()
}

#[tokio::test]
async fn ai_crowd_waits_out_busy_replies_and_reports_queue_positions() -> TestResult {
    let host = serve(Fake::default()).await?;
    let config: drill::ai_crowd::AiCrowd = drill::parse(
        &format!(
            r#"
            host = "{host}"
            users = 12
            rounds = 2
            ramp_seconds = 0.1
            think_seconds = 0
            busy_retry_seconds = 0.05
            max_queue_wait_seconds = 5
            max_queue_position_p95 = 10

            [thresholds]
            min_success_percent = 100
            [thresholds.max_p95_seconds]
            notebook_ai = 5
            "#
        ),
        Path::new("ai.toml"),
    )?;

    let report = drill::ai_crowd::run(config, generated("ai", 12)?).await?;

    assert!(report.passed, "{report}");
    assert_eq!(measure(&report, "queue_busy_replies"), Some(12.0));
    assert_eq!(measure(&report, "queue_position_p95"), Some(4.0));
    let asked = report
        .flows
        .iter()
        .find(|f| f.flow == "notebook_ai")
        .ok_or("no notebook_ai flow")?;
    assert_eq!((asked.requests, asked.succeeded), (24, 24));
    Ok(())
}

fn storm(host: &str, max_at_once: u32) -> Result<drill::booking::BookingStorm, Box<dyn Error>> {
    Ok(drill::parse(
        &format!(
            r#"
            host = "{host}"
            requesters = 20
            attempts_per_requester = 2
            starts_at = "{NINE}"
            minutes = 60
            window_from = "2027-01-11T00:00:00Z"
            window_to = "2027-01-12T00:00:00Z"
            previews = 5
            max_confirmed_at_once = {max_at_once}

            [preview]
            cohort_id = "00000000-0000-7000-8000-000000000001"
            lab_id = "00000000-0000-7000-8000-000000000002"
            lab_version = 1
            starts_at = "{NINE}"
            minutes = 90

            [thresholds]
            min_success_percent = 100
            "#
        ),
        Path::new("storm.toml"),
    )?)
}

#[tokio::test]
async fn booking_storm_passes_when_refusals_hold_the_seat_limit() -> TestResult {
    let fake = Fake::default();
    fake.with(|book| book.seats = 3);
    let host = serve(fake.clone()).await?;

    let report =
        drill::booking::run(storm(&host, 3)?, generated("s", 20)?, generated("t", 2)?).await?;

    assert!(report.passed, "{report}");
    assert_eq!(measure(&report, "practice_accepted"), Some(3.0));
    assert_eq!(measure(&report, "practice_refused_as_expected"), Some(37.0));
    assert_eq!(fake.with(|book| book.cancelled), 3);
    Ok(())
}

#[tokio::test]
async fn booking_storm_fails_on_a_double_booked_share() -> TestResult {
    let fake = Fake::default();
    fake.with(|book| {
        book.seats = 5;
        book.one_share = true;
    });
    let host = serve(fake).await?;

    let report =
        drill::booking::run(storm(&host, 5)?, generated("s", 20)?, generated("t", 1)?).await?;

    assert!(!report.passed, "{report}");
    let clash = report
        .checks
        .iter()
        .find(|c| c.rule.contains("double-book a GPU share"))
        .ok_or("no share check")?;
    assert!(!clash.passed);
    Ok(())
}

#[tokio::test]
async fn booking_storm_fails_when_more_are_confirmed_than_allowed() -> TestResult {
    let fake = Fake::default();
    fake.with(|book| book.seats = 4);
    let host = serve(fake).await?;

    let report =
        drill::booking::run(storm(&host, 2)?, generated("s", 20)?, generated("t", 1)?).await?;

    assert!(!report.passed, "{report}");
    Ok(())
}

fn lab_day(host: &str) -> Result<drill::lab_day::LabDay, Box<dyn Error>> {
    let config: drill::lab_day::LabDay = drill::parse(
        &format!(
            r#"
            host = "{host}"
            ramp_seconds = 0.05
            runtime = "cpu_server"
            session_seconds = 0.5
            autosave_every_seconds = 0.2
            check_every_seconds = 0.3

            [[lab]]
            lab_id = "00000000-0000-7000-8000-00000000000a"
            lab_version = 1
            cohort_id = "00000000-0000-7000-8000-00000000000b"
            students = 3
            starts_at = "{NINE}"
            minutes = 90

            [[lab]]
            lab_id = "00000000-0000-7000-8000-00000000000c"
            lab_version = 1
            cohort_id = "00000000-0000-7000-8000-00000000000d"
            students = 3
            starts_at = "{NINE}"
            minutes = 90

            [thresholds]
            min_success_percent = 50
            [thresholds.max_p95_seconds]
            autosave = 5
            notebook_start = 5
            "#
        ),
        Path::new("lab-day.toml"),
    )?;
    Ok(config)
}

#[tokio::test]
async fn lab_day_books_turns_autosaves_and_checks_work() -> TestResult {
    let fake = Fake::default();
    let host = serve(fake.clone()).await?;
    let config = lab_day(&host)?;

    let report = drill::lab_day::run(config, generated("s", 6)?, generated("t", 2)?).await?;

    assert!(report.passed, "{report}");
    assert_eq!(measure(&report, "gpu_turns_planned"), Some(2.0));
    let (autosaves, checks, cancelled) =
        fake.with(|book| (book.autosaves, book.checks, book.cancelled));
    assert_eq!(autosaves, 12);
    assert_eq!(checks, 12);
    let checked = report
        .flows
        .iter()
        .find(|f| f.flow == "check_my_work")
        .ok_or("no check_my_work flow")?;
    assert_eq!((checked.requests, checked.succeeded), (6, 6));
    assert_eq!(cancelled, 2);
    Ok(())
}

#[tokio::test]
async fn booking_storm_counts_a_server_error_as_a_wrong_refusal() -> TestResult {
    let fake = Fake::default();
    fake.with(|book| book.broken = true);
    let host = serve(fake).await?;

    let report =
        drill::booking::run(storm(&host, 3)?, generated("s", 20)?, generated("t", 1)?).await?;

    assert!(!report.passed, "{report}");
    assert_eq!(
        measure(&report, "practice_refused_unexpectedly"),
        Some(40.0)
    );
    Ok(())
}

#[tokio::test]
async fn lab_day_cancels_the_first_lab_when_the_second_is_refused() -> TestResult {
    let fake = Fake::default();
    fake.with(|book| book.labs_allowed = Some(1));
    let host = serve(fake.clone()).await?;

    let refused =
        drill::lab_day::run(lab_day(&host)?, generated("s", 6)?, generated("t", 2)?).await;

    assert!(refused.is_err());
    let (cancelled, states) = fake.with(|book| {
        let states: Vec<Value> = book
            .reservations
            .iter()
            .map(|r| r["state"].clone())
            .collect();
        (book.cancelled, states)
    });
    assert_eq!(cancelled, 1);
    assert_eq!(states, [json!("cancelled")]);
    Ok(())
}
