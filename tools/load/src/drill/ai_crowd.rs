use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Client, Common, DrillError, DrillReport, Record, Tally, arrival, percentile};
use crate::accounts::Account;
use crate::host::{Host, Session};
use crate::scenario::Seconds;

pub const ASK_PATH: &str = "/api/chat/notebook-ai/ask";
const ACTIONS: [&str; 4] = ["explain", "hint", "check", "fix_error"];
const CODE: &str = "import numpy as np\nx = np.arange(6).reshape(2, 3)\nprint(x @ x)\n";
const ERROR: &str = "ValueError: matmul: Input operand 1 has a mismatch in its core dimension 0";

#[derive(Debug, Deserialize)]
pub struct AiCrowd {
    #[serde(flatten)]
    pub common: Common,
    pub users: NonZeroU32,
    pub rounds: NonZeroU32,
    pub think_seconds: Seconds,
    pub busy_retry_seconds: Seconds,
    pub max_queue_wait_seconds: Seconds,
    #[serde(default)]
    pub chat: bool,
    #[serde(default)]
    pub experiment_id: Option<String>,
    #[serde(default)]
    pub max_queue_position_p95: Option<u32>,
}

struct Person {
    tally: Tally,
    positions: Vec<u32>,
}

pub async fn run(drill: AiCrowd, accounts: Vec<Account>) -> Result<DrillReport, DrillError> {
    let users = usize::try_from(drill.users.get()).unwrap_or(usize::MAX);
    if accounts.len() < users {
        return Err(DrillError::Setup(format!(
            "the drill needs {users} accounts but the accounts file holds {}",
            accounts.len()
        )));
    }
    let client =
        Arc::new(Client::new(&drill.common.host).map_err(|e| DrillError::Setup(e.to_string()))?);
    let host =
        Arc::new(Host::new(&drill.common.host).map_err(|e| DrillError::Setup(e.to_string()))?);
    let drill = Arc::new(drill);
    let mut people = Vec::new();
    for (index, account) in accounts.into_iter().take(users).enumerate() {
        let (client, host, drill) = (Arc::clone(&client), Arc::clone(&host), Arc::clone(&drill));
        people.push(tokio::spawn(async move {
            tokio::time::sleep(arrival(drill.common.ramp_seconds, index, users)).await;
            person(&client, &host, &drill, &account, index).await
        }));
    }
    let mut tally = Tally::default();
    let mut positions = Vec::new();
    for handle in people {
        let person = handle
            .await
            .map_err(|e| DrillError::Setup(format!("a simulated user stopped: {e}")))?;
        tally.absorb(person.tally);
        positions.extend(person.positions);
    }
    positions.sort_unstable();
    let mut report = DrillReport::new("ai-crowd", &drill.common, &tally);
    report.measure(
        "queue_busy_replies",
        f64::from(u32::try_from(positions.len()).unwrap_or(u32::MAX)),
    );
    for (name, percent) in [
        ("queue_position_p50", 50),
        ("queue_position_p95", 95),
        ("queue_position_max", 100),
    ] {
        report.measure(
            name,
            f64::from(percentile(&positions, percent).unwrap_or(0)),
        );
    }
    if let Some(limit) = drill.max_queue_position_p95 {
        let p95 = percentile(&positions, 95).unwrap_or(0);
        report.check(
            format!("queue position p95 {p95} is at most {limit}"),
            p95 <= limit,
        );
    }
    Ok(report)
}

async fn person(
    client: &Client,
    host: &Host,
    drill: &AiCrowd,
    account: &Account,
    index: usize,
) -> Person {
    let mut tally = Tally::default();
    let mut positions = Vec::new();
    let Some(agent) = super::sign_in(client, account, &mut tally).await else {
        return Person { tally, positions };
    };
    let session = Session::from_cookie(agent.cookie());
    let model = if drill.chat {
        match host.chat_model(&session).await {
            Ok(model) => Some(model),
            Err(failure) => {
                tally.push(Record {
                    flow: "chat",
                    elapsed: Duration::ZERO,
                    ok: false,
                    reason: Some(failure.to_string()),
                });
                None
            }
        }
    } else {
        None
    };
    for round in 0..drill.rounds.get() {
        let action = ACTIONS[(index + usize::try_from(round).unwrap_or(0)) % ACTIONS.len()];
        let mut body = json!({ "action": action, "code": CODE });
        if action == "fix_error" {
            body["error"] = json!(ERROR);
        }
        if let Some(experiment) = &drill.experiment_id {
            body["experiment_id"] = json!(experiment);
        }
        let patience = Patience {
            flow: "notebook_ai",
            retry: drill.busy_retry_seconds.duration(),
            limit: drill.max_queue_wait_seconds.duration(),
        };
        ask(client, &agent, &patience, &body, &mut tally, &mut positions).await;
        if let Some(model) = &model {
            match host.ask(&session, model).await {
                Ok(answer) => {
                    tally.push(Record {
                        flow: "chat",
                        elapsed: answer.total,
                        ok: true,
                        reason: None,
                    });
                    tally.push(Record {
                        flow: "chat_first_token",
                        elapsed: answer.first_token,
                        ok: true,
                        reason: None,
                    });
                }
                Err(failure) => tally.push(Record {
                    flow: "chat",
                    elapsed: Duration::ZERO,
                    ok: false,
                    reason: Some(failure.to_string()),
                }),
            }
        }
        tokio::time::sleep(drill.think_seconds.duration()).await;
    }
    Person { tally, positions }
}

pub struct Patience {
    pub flow: &'static str,
    pub retry: Duration,
    pub limit: Duration,
}

pub async fn ask(
    client: &Client,
    agent: &super::Agent,
    patience: &Patience,
    body: &Value,
    tally: &mut Tally,
    positions: &mut Vec<u32>,
) {
    let started = Instant::now();
    loop {
        let outcome = client.call(agent, Method::POST, ASK_PATH, Some(body)).await;
        let state = outcome.body.get("state").and_then(Value::as_str);
        if outcome.ok() && state == Some("busy") {
            let position = outcome
                .body
                .get("position")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            positions.push(u32::try_from(position).unwrap_or(u32::MAX));
            if started.elapsed() + patience.retry > patience.limit {
                tally.push(Record {
                    flow: patience.flow,
                    elapsed: started.elapsed(),
                    ok: false,
                    reason: Some("still queued at the wait limit".to_owned()),
                });
                return;
            }
            tokio::time::sleep(patience.retry).await;
            continue;
        }
        let ok = outcome.ok() && state == Some("answered");
        let reason = if ok {
            None
        } else if outcome.ok() {
            Some(format!("{} unexpected state", outcome.status))
        } else {
            Some(outcome.reason())
        };
        tally.push(Record {
            flow: patience.flow,
            elapsed: started.elapsed(),
            ok,
            reason,
        });
        return;
    }
}
