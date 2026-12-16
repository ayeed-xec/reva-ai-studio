use std::collections::BTreeSet;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, PoisonError};

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use super::overlap::{self, Reservation, Turn};
use super::{Agent, Client, Common, DrillError, DrillReport, Record, Tally, arrival};
use crate::accounts::Account;

pub const REQUESTS_PATH: &str = "/api/planner/requests";
pub const PREVIEW_PATH: &str = "/api/planner/preview";
pub const CALENDAR_PATH: &str = "/api/planner/calendar";

#[derive(Debug, Deserialize)]
pub struct BookingStorm {
    #[serde(flatten)]
    pub common: Common,
    pub requesters: NonZeroU32,
    pub attempts_per_requester: NonZeroU32,
    pub starts_at: String,
    pub minutes: u32,
    pub window_from: String,
    pub window_to: String,
    #[serde(default)]
    pub previews: u32,
    #[serde(default)]
    pub preview: Option<Preview>,
    #[serde(default = "refusals")]
    pub allowed_refusals: Vec<String>,
    #[serde(default)]
    pub max_confirmed_at_once: Option<u32>,
    #[serde(default = "yes")]
    pub cancel_after: bool,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    pub cohort_id: String,
    pub lab_id: String,
    pub lab_version: i32,
    pub starts_at: String,
    pub minutes: u32,
}

impl BookingStorm {
    fn check_inputs(&self, students: usize, requesters: usize) -> Result<(), DrillError> {
        if students < requesters {
            return Err(DrillError::Setup(format!(
                "the drill needs {requesters} requester accounts but the accounts file holds {students}"
            )));
        }
        if self.previews > 0 && self.preview.is_none() {
            return Err(DrillError::Setup(
                "previews is above zero, so the drill needs a [preview] table".to_owned(),
            ));
        }
        Ok(())
    }

    fn resolve_times(&mut self) -> Result<(), DrillError> {
        self.starts_at = super::when(&self.starts_at)?;
        self.window_from = super::when(&self.window_from)?;
        self.window_to = super::when(&self.window_to)?;
        if let Some(preview) = self.preview.as_mut() {
            preview.starts_at = super::when(&preview.starts_at)?;
        }
        Ok(())
    }
}

fn refusals() -> Vec<String> {
    vec!["calendar_conflict".to_owned(), "practice_limit".to_owned()]
}

fn yes() -> bool {
    true
}

struct Attempts {
    tally: Tally,
    accepted: Vec<String>,
    refused: usize,
    unexpected: usize,
    agent: Option<Agent>,
}

pub async fn run(
    mut drill: BookingStorm,
    students: Vec<Account>,
    staff: Vec<Account>,
) -> Result<DrillReport, DrillError> {
    drill.resolve_times()?;
    let requesters = usize::try_from(drill.requesters.get()).unwrap_or(usize::MAX);
    drill.check_inputs(students.len(), requesters)?;
    let client =
        Arc::new(Client::new(&drill.common.host).map_err(|e| DrillError::Setup(e.to_string()))?);
    let mut tally = Tally::default();
    let Some(first_staff) = staff.first() else {
        return Err(DrillError::Setup(
            "the drill needs a staff accounts file to read the calendar back".to_owned(),
        ));
    };
    let Some(reader) = super::sign_in(&client, first_staff, &mut tally).await else {
        return Err(DrillError::Setup(format!(
            "the staff account {} could not sign in",
            first_staff.username
        )));
    };
    let before = calendar(&client, &reader, &drill, &mut tally).await?;
    let drill = Arc::new(drill);
    let ledger: Ledger = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    for (index, account) in students.into_iter().take(requesters).enumerate() {
        let (client, drill, ledger) =
            (Arc::clone(&client), Arc::clone(&drill), Arc::clone(&ledger));
        handles.push(tokio::spawn(async move {
            tokio::time::sleep(arrival(drill.common.ramp_seconds, index, requesters)).await;
            requester(&client, &drill, &account, &ledger).await
        }));
    }
    let mut previewers = Vec::new();
    if let Some(preview) = drill.preview.clone() {
        let count = usize::try_from(drill.previews).unwrap_or(0);
        for index in 0..count {
            let account = staff[index % staff.len()].clone();
            let (client, preview, ramp) = (
                Arc::clone(&client),
                preview.clone(),
                drill.common.ramp_seconds,
            );
            previewers.push(tokio::spawn(async move {
                tokio::time::sleep(arrival(ramp, index, count)).await;
                previewer(&client, &account, &preview).await
            }));
        }
    }
    let result = settle(&client, &reader, &drill, handles, previewers, &mut tally).await;
    let created: Vec<(Agent, String)> = ledger
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let leaked = cleanup(
        &client,
        &created,
        drill.cancel_after || result.is_err(),
        &mut tally,
    )
    .await;
    if !leaked.is_empty() {
        eprintln!(
            "These reservations could not be cancelled; cancel them by hand on the planner page: {}",
            leaked.join(", ")
        );
    }
    let (attempts, after, turns) = result?;
    let accepted: BTreeSet<String> = created.into_iter().map(|(_, id)| id).collect();
    let refused: usize = attempts.iter().map(|attempt| attempt.refused).sum();
    let unexpected: usize = attempts.iter().map(|attempt| attempt.unexpected).sum();
    for attempt in attempts {
        tally.absorb(attempt.tally);
    }

    let mut report = DrillReport::new("booking-storm", &drill.common, &tally);
    let found = Found {
        accepted: &accepted,
        refused,
        unexpected,
        before: &before,
        after: &after,
        turns: &turns,
    };
    judge(&mut report, &drill, &found);
    if drill.cancel_after {
        report.check(
            format!(
                "{} reservations were left uncancelled (must be 0)",
                leaked.len()
            ),
            leaked.is_empty(),
        );
    }
    Ok(report)
}

struct Found<'a> {
    accepted: &'a BTreeSet<String>,
    refused: usize,
    unexpected: usize,
    before: &'a [Reservation],
    after: &'a [Reservation],
    turns: &'a [Turn],
}

fn judge(report: &mut DrillReport, drill: &BookingStorm, found: &Found<'_>) {
    let labs_before = found.before.iter().filter(|r| r.kind == "lab").count();
    let shares = overlap::double_booked_shares(found.turns);
    let people = overlap::double_booked_people(found.after, "practice");
    let at_once = overlap::most_at_once(found.after, "practice");
    let seen: BTreeSet<&str> = found.after.iter().map(|r| r.id.as_str()).collect();
    let lost = found
        .accepted
        .iter()
        .filter(|id| !seen.contains(id.as_str()))
        .count();
    let labs_after = found.after.iter().filter(|r| r.kind == "lab").count();

    let count = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    report.measure("practice_accepted", count(found.accepted.len()));
    report.measure("practice_refused_as_expected", count(found.refused));
    report.measure("practice_refused_unexpectedly", count(found.unexpected));
    report.measure("practice_confirmed_at_once_max", count(at_once));
    report.measure("turns_read_back", count(found.turns.len()));
    report.check(
        format!(
            "{} turns double-book a GPU share or a person (must be 0)",
            shares.len()
        ),
        shares.is_empty(),
    );
    report.check(
        format!(
            "{} practice bookings overlap for one person (must be 0)",
            people.len()
        ),
        people.is_empty(),
    );
    report.check(
        format!(
            "{} refusals were not one of {:?} (must be 0)",
            found.unexpected, drill.allowed_refusals
        ),
        found.unexpected == 0,
    );
    report.check(
        format!("{lost} accepted bookings are missing from the calendar read-back (must be 0)"),
        lost == 0,
    );
    report.check(
        format!("lab previews left {labs_before} lab bookings unchanged (now {labs_after})"),
        labs_before == labs_after,
    );
    if let Some(limit) = drill.max_confirmed_at_once {
        report.check(
            format!("at most {limit} practice bookings confirmed at once (saw {at_once})"),
            u32::try_from(at_once).unwrap_or(u32::MAX) <= limit,
        );
    }
    for (index, (first, second)) in shares.iter().chain(people.iter()).take(10).enumerate() {
        report.note(format!("clash {}: {first} and {second}", index + 1));
    }
}

type Ledger = Arc<Mutex<Vec<(Agent, String)>>>;

async fn settle(
    client: &Client,
    reader: &Agent,
    drill: &BookingStorm,
    handles: Vec<tokio::task::JoinHandle<Attempts>>,
    previewers: Vec<tokio::task::JoinHandle<Tally>>,
    tally: &mut Tally,
) -> Result<(Vec<Attempts>, Vec<Reservation>, Vec<Turn>), DrillError> {
    let mut attempts = Vec::new();
    for handle in handles {
        match handle.await {
            Ok(attempt) => attempts.push(attempt),
            Err(error) => tally.push(stopped(&error)),
        }
    }
    for handle in previewers {
        match handle.await {
            Ok(previews) => tally.absorb(previews),
            Err(error) => tally.push(stopped(&error)),
        }
    }
    let after = calendar(client, reader, drill, tally).await?;
    let turns = read_turns(client, reader, &after, tally).await;
    Ok((attempts, after, turns))
}

fn stopped(error: &tokio::task::JoinError) -> Record {
    Record {
        flow: "task",
        elapsed: std::time::Duration::ZERO,
        ok: false,
        reason: Some(format!("a simulated user stopped: {error}")),
    }
}

async fn cleanup(
    client: &Client,
    created: &[(Agent, String)],
    cancel: bool,
    tally: &mut Tally,
) -> Vec<String> {
    let mut leaked = Vec::new();
    if !cancel {
        return leaked;
    }
    for (agent, id) in created {
        let path = format!("/api/planner/reservations/{id}/cancel");
        let body = json!({ "reason": "load test cleanup" });
        let outcome = client.call(agent, Method::POST, &path, Some(&body)).await;
        tally.outcome("cancel", &outcome);
        if !outcome.ok() {
            leaked.push(id.clone());
        }
    }
    leaked
}

async fn read_turns(
    client: &Client,
    reader: &Agent,
    after: &[Reservation],
    tally: &mut Tally,
) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    for reservation in after.iter().filter(|r| r.live()) {
        let path = format!("/api/planner/reservations/{}/turns", reservation.id);
        let outcome = client.call(reader, Method::GET, &path, None).await;
        match serde_json::from_value::<Vec<Turn>>(outcome.body.clone()) {
            Ok(read) if outcome.ok() => {
                tally.outcome("turns_read", &outcome);
                turns.extend(read);
            }
            _ => tally.push(Record {
                flow: "turns_read",
                elapsed: outcome.elapsed,
                ok: false,
                reason: Some(if outcome.ok() {
                    "turns the tool cannot read".to_owned()
                } else {
                    outcome.reason()
                }),
            }),
        }
    }
    turns
}

async fn calendar(
    client: &Client,
    reader: &Agent,
    drill: &BookingStorm,
    tally: &mut Tally,
) -> Result<Vec<Reservation>, DrillError> {
    let path = format!(
        "{CALENDAR_PATH}?from={}&to={}",
        encode(&drill.window_from),
        encode(&drill.window_to)
    );
    let outcome = client.call(reader, Method::GET, &path, None).await;
    tally.outcome("calendar_read", &outcome);
    if !outcome.ok() {
        return Err(DrillError::Setup(format!(
            "{CALENDAR_PATH} answered {}, so bookings cannot be read back",
            outcome.reason()
        )));
    }
    serde_json::from_value(outcome.body).map_err(|e| {
        DrillError::Setup(format!(
            "{CALENDAR_PATH} sent a calendar the tool cannot read: {e}"
        ))
    })
}

fn encode(value: &str) -> String {
    value.replace('+', "%2B").replace(':', "%3A")
}

async fn requester(
    client: &Client,
    drill: &BookingStorm,
    account: &Account,
    ledger: &Ledger,
) -> Attempts {
    let mut attempts = Attempts {
        tally: Tally::default(),
        accepted: Vec::new(),
        refused: 0,
        unexpected: 0,
        agent: None,
    };
    let Some(agent) = super::sign_in(client, account, &mut attempts.tally).await else {
        return attempts;
    };
    for _ in 0..drill.attempts_per_requester.get() {
        let body = json!({
            "kind": "practice",
            "startsAt": drill.starts_at,
            "minutes": drill.minutes,
            "reason": "load test practice",
        });
        let outcome = client
            .call(&agent, Method::POST, REQUESTS_PATH, Some(&body))
            .await;
        let expected_refusal = outcome.status == 409
            && outcome
                .code
                .as_ref()
                .is_some_and(|code| drill.allowed_refusals.contains(code));
        let id = outcome.body.get("id").and_then(Value::as_str);
        if let (true, Some(id)) = (outcome.ok(), id) {
            attempts.accepted.push(id.to_owned());
            ledger
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((agent.clone(), id.to_owned()));
        } else if outcome.ok() {
            attempts.unexpected += 1;
        } else if expected_refusal {
            attempts.refused += 1;
        } else {
            attempts.unexpected += 1;
        }
        attempts.tally.push(Record {
            flow: "practice_request",
            elapsed: outcome.elapsed,
            ok: (outcome.ok() && id.is_some()) || expected_refusal,
            reason: if outcome.ok() && id.is_none() {
                Some("accepted without a reservation id".to_owned())
            } else {
                (!outcome.ok() && !expected_refusal).then(|| outcome.reason())
            },
        });
    }
    attempts.agent = Some(agent);
    attempts
}

async fn previewer(client: &Client, account: &Account, preview: &Preview) -> Tally {
    let mut tally = Tally::default();
    let Some(agent) = super::sign_in(client, account, &mut tally).await else {
        return tally;
    };
    let body = json!({
        "cohortId": preview.cohort_id,
        "assignmentId": null,
        "labId": preview.lab_id,
        "labVersion": preview.lab_version,
        "startsAt": preview.starts_at,
        "minutes": preview.minutes,
        "repeatWeeks": 0,
    });
    let outcome = client
        .call(&agent, Method::POST, PREVIEW_PATH, Some(&body))
        .await;
    tally.outcome("lab_preview", &outcome);
    tally
}
