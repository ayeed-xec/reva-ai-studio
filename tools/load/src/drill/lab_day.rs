use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use super::ai_crowd::{Patience, ask};
use super::overlap::{self, Turn};
use super::{Agent, Client, Common, DrillError, DrillReport, Tally, arrival};
use crate::accounts::Account;
use crate::scenario::Seconds;

pub const BOOK_LAB_PATH: &str = "/api/planner/labs";
const CODE: &str = "import numpy as np\nweights = np.ones((3, 3))\nprint(weights.sum())\n";

#[derive(Debug, Deserialize)]
pub struct LabDay {
    #[serde(flatten)]
    pub common: Common,
    pub runtime: String,
    pub session_seconds: Seconds,
    pub autosave_every_seconds: Seconds,
    pub check_every_seconds: Seconds,
    #[serde(default = "two")]
    pub busy_retry_seconds: Seconds,
    #[serde(default = "sixty")]
    pub max_queue_wait_seconds: Seconds,
    #[serde(default = "yes")]
    pub book_turns: bool,
    #[serde(default = "yes")]
    pub cancel_after: bool,
    #[serde(rename = "lab")]
    pub labs: Vec<Lab>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Lab {
    pub lab_id: String,
    pub lab_version: i32,
    pub cohort_id: String,
    #[serde(default)]
    pub experiment_id: Option<String>,
    pub students: usize,
    pub starts_at: String,
    pub minutes: u32,
}

fn two() -> Seconds {
    Seconds::from(std::time::Duration::from_secs(2))
}

fn sixty() -> Seconds {
    Seconds::from(std::time::Duration::from_secs(60))
}

fn yes() -> bool {
    true
}

struct Booking {
    staff: Agent,
    reservations: Vec<String>,
}

pub async fn run(
    mut drill: LabDay,
    students: Vec<Account>,
    staff: Vec<Account>,
) -> Result<DrillReport, DrillError> {
    for lab in &mut drill.labs {
        lab.starts_at = super::when(&lab.starts_at)?;
    }
    let needed: usize = drill.labs.iter().map(|lab| lab.students).sum();
    if drill.labs.is_empty() {
        return Err(DrillError::Setup("the drill names no [[lab]]".to_owned()));
    }
    if students.len() < needed {
        return Err(DrillError::Setup(format!(
            "the labs need {needed} student accounts but the accounts file holds {}",
            students.len()
        )));
    }
    if drill.book_turns && staff.is_empty() {
        return Err(DrillError::Setup(
            "book_turns needs a staff accounts file with one teacher per lab".to_owned(),
        ));
    }
    let client =
        Arc::new(Client::new(&drill.common.host).map_err(|e| DrillError::Setup(e.to_string()))?);
    let mut tally = Tally::default();
    let mut bookings = Vec::new();
    let drill = Arc::new(drill);
    let result = lesson(&client, &drill, students, &staff, &mut bookings, &mut tally).await;
    let leaked = cleanup(
        &client,
        &bookings,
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
    let (turns_before, turns_after) = result?;

    let mut report = DrillReport::new("lab-day", &drill.common, &tally);
    if drill.book_turns {
        judge_turns(&mut report, &turns_before, &turns_after);
    }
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

async fn lesson(
    client: &Arc<Client>,
    drill: &Arc<LabDay>,
    students: Vec<Account>,
    staff: &[Account],
    bookings: &mut Vec<Booking>,
    tally: &mut Tally,
) -> Result<(Vec<Turn>, Vec<Turn>), DrillError> {
    let mut turns_before = Vec::new();
    if drill.book_turns {
        for (index, lab) in drill.labs.iter().enumerate() {
            let teacher = &staff[index % staff.len()];
            let booking = book(client, teacher, lab, tally).await?;
            turns_before.extend(read_turns(client, &booking, tally).await);
            let empty = booking.reservations.is_empty();
            bookings.push(booking);
            if empty {
                return Err(DrillError::Setup(format!(
                    "{BOOK_LAB_PATH} accepted the lab {} without a reservation id",
                    lab.lab_id
                )));
            }
        }
    }

    let mut handles = Vec::new();
    let mut accounts = students.into_iter();
    for lab in &drill.labs {
        for index in 0..lab.students {
            let Some(account) = accounts.next() else {
                break;
            };
            let (client, drill, lab) = (Arc::clone(client), Arc::clone(drill), lab.clone());
            let count = lab.students;
            handles.push(tokio::spawn(async move {
                tokio::time::sleep(arrival(drill.common.ramp_seconds, index, count)).await;
                student(&client, &drill, &lab, &account).await
            }));
        }
    }
    for handle in handles {
        match handle.await {
            Ok(student) => tally.absorb(student),
            Err(error) => tally.push(super::Record {
                flow: "student_task",
                elapsed: std::time::Duration::ZERO,
                ok: false,
                reason: Some(format!("a simulated student stopped: {error}")),
            }),
        }
    }

    let mut turns_after = Vec::new();
    for booking in bookings.iter() {
        turns_after.extend(read_turns(client, booking, tally).await);
    }
    Ok((turns_before, turns_after))
}

async fn cleanup(
    client: &Client,
    bookings: &[Booking],
    cancel: bool,
    tally: &mut Tally,
) -> Vec<String> {
    let mut leaked = Vec::new();
    for booking in bookings {
        for id in &booking.reservations {
            if !cancel {
                continue;
            }
            let path = format!("/api/planner/reservations/{id}/cancel");
            let body = json!({ "reason": "load test cleanup" });
            let outcome = client
                .call(&booking.staff, Method::POST, &path, Some(&body))
                .await;
            tally.outcome("planner_cancel", &outcome);
            if !outcome.ok() {
                leaked.push(id.clone());
            }
        }
    }
    leaked
}

fn judge_turns(report: &mut DrillReport, turns_before: &[Turn], turns_after: &[Turn]) {
    let clashes = overlap::double_booked_shares(turns_before);
    let shares: BTreeSet<&str> = turns_before.iter().map(|t| t.share_id.as_str()).collect();
    let count = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    report.measure("gpu_turns_planned", count(turns_before.len()));
    report.measure("gpu_shares_used", count(shares.len()));
    let mut states: BTreeMap<String, usize> = BTreeMap::new();
    for turn in turns_after {
        *states.entry(turn.state.clone()).or_default() += 1;
    }
    for (state, n) in states {
        report.measure(&format!("gpu_turns_{state}_at_end"), count(n));
    }
    report.check(
        format!(
            "{} GPU turns were planned for the labs (must be above 0)",
            turns_before.len()
        ),
        !turns_before.is_empty(),
    );
    report.check(
        format!(
            "{} planned turns double-book a share or a person (must be 0)",
            clashes.len()
        ),
        clashes.is_empty(),
    );
    report.check(
        format!(
            "{} GPU turns were read back at the end (must be above 0)",
            turns_after.len()
        ),
        !turns_after.is_empty(),
    );
    let late = overlap::double_booked_shares(turns_after);
    report.check(
        format!(
            "{} turns double-book at the end of the session (must be 0)",
            late.len()
        ),
        late.is_empty(),
    );
}

async fn book(
    client: &Client,
    teacher: &Account,
    lab: &Lab,
    tally: &mut Tally,
) -> Result<Booking, DrillError> {
    let Some(staff) = super::sign_in(client, teacher, tally).await else {
        return Err(DrillError::Setup(format!(
            "the teacher {} could not sign in",
            teacher.username
        )));
    };
    let body = json!({
        "cohortId": lab.cohort_id,
        "assignmentId": null,
        "labId": lab.lab_id,
        "labVersion": lab.lab_version,
        "startsAt": lab.starts_at,
        "minutes": lab.minutes,
        "repeatWeeks": 0,
    });
    let outcome = client
        .call(&staff, Method::POST, BOOK_LAB_PATH, Some(&body))
        .await;
    tally.outcome("planner_book_lab", &outcome);
    if !outcome.ok() {
        return Err(DrillError::Setup(format!(
            "{BOOK_LAB_PATH} refused the lab {}: {}",
            lab.lab_id,
            outcome.reason()
        )));
    }
    let listed = outcome
        .body
        .get("reservations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let reservations: Vec<String> = listed
        .iter()
        .filter_map(|r| r.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    if reservations.len() < listed.len() || listed.is_empty() {
        tally.push(super::Record {
            flow: "planner_book_lab",
            elapsed: outcome.elapsed,
            ok: false,
            reason: Some("accepted without a reservation id".to_owned()),
        });
    }
    Ok(Booking {
        staff,
        reservations,
    })
}

async fn read_turns(client: &Client, booking: &Booking, tally: &mut Tally) -> Vec<Turn> {
    let mut turns = Vec::new();
    for id in &booking.reservations {
        let path = format!("/api/planner/reservations/{id}/turns");
        let outcome = client.call(&booking.staff, Method::GET, &path, None).await;
        match serde_json::from_value::<Vec<Turn>>(outcome.body.clone()) {
            Ok(read) if outcome.ok() => {
                tally.outcome("planner_turns_read", &outcome);
                turns.extend(read);
            }
            _ => tally.push(super::Record {
                flow: "planner_turns_read",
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

async fn student(client: &Client, drill: &LabDay, lab: &Lab, account: &Account) -> Tally {
    let mut tally = Tally::default();
    let Some(agent) = super::sign_in(client, account, &mut tally).await else {
        return tally;
    };
    let page = format!("/api/notebooks/labs/{}", lab.lab_id);
    let outcome = client.call(&agent, Method::GET, &page, None).await;
    tally.outcome("lab_open", &outcome);
    let start = json!({ "runtime": drill.runtime });
    let outcome = client
        .call(&agent, Method::POST, &format!("{page}/start"), Some(&start))
        .await;
    tally.outcome("notebook_start", &outcome);
    if !outcome.ok() {
        return tally;
    }
    let began = Instant::now();
    let save_every = drill.autosave_every_seconds.duration();
    let check_every = drill.check_every_seconds.duration();
    let (mut next_save, mut next_check) = (save_every, check_every);
    let end = drill.session_seconds.duration();
    loop {
        let wake = next_save.min(next_check);
        if wake > end {
            break;
        }
        tokio::time::sleep(wake.saturating_sub(began.elapsed())).await;
        if next_save <= next_check {
            let body = json!({ "note": "autosave" });
            let outcome = client
                .call(
                    &agent,
                    Method::POST,
                    &format!("{page}/versions"),
                    Some(&body),
                )
                .await;
            tally.outcome("autosave", &outcome);
            next_save += save_every;
        } else {
            let mut body = json!({ "action": "check", "code": CODE });
            if let Some(experiment) = &lab.experiment_id {
                body["experiment_id"] = json!(experiment);
            }
            let patience = Patience {
                flow: "check_my_work",
                retry: drill.busy_retry_seconds.duration(),
                limit: drill.max_queue_wait_seconds.duration(),
            };
            ask(
                client,
                &agent,
                &patience,
                &body,
                &mut tally,
                &mut Vec::new(),
            )
            .await;
            next_check += check_every;
        }
    }
    let outcome = client
        .call(
            &agent,
            Method::POST,
            &format!("{page}/stop"),
            Some(&json!({})),
        )
        .await;
    tally.outcome("notebook_stop", &outcome);
    tally
}
