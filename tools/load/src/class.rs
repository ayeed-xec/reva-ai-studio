use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::task::{JoinError, JoinSet};
use tokio::time::Instant;

use crate::accounts::Account;
use crate::host::{Answer, Failure, Host, Session};
use crate::scenario::Scenario;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Flow {
    SignIn,
    LabOpen,
    Chat,
    LabCall,
}

impl fmt::Display for Flow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::SignIn => "sign-in",
            Self::LabOpen => "lab open",
            Self::Chat => "chat",
            Self::LabCall => "lab call",
        })
    }
}

#[derive(Debug)]
pub struct Sample {
    pub flow: Flow,
    pub outcome: Result<Timing, String>,
}

#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub total: Duration,
    pub first_token: Option<Duration>,
    pub queue_wait: Option<Duration>,
}

pub struct Plan {
    pub model: String,
    pub lab: LabPlan,
}

pub enum LabPlan {
    Off,
    Absent { path: &'static str },
    Open { id: String },
}

#[derive(Debug, thiserror::Error)]
pub enum PreflightError {
    #[error("the accounts file lists no student to check the host with")]
    NoAccounts,
    #[error(
        "the first account, {username}, could not sign in, so the class was not started: {source}"
    )]
    SignIn { username: String, source: Failure },
    #[error("the student chat model could not be listed, so the class was not started: {0}")]
    Model(Failure),
    #[error("the lab flow failed for the first account, so the class was not started: {0}")]
    Lab(Failure),
}

#[derive(Debug, thiserror::Error)]
#[error("a simulated student stopped before finishing: {0}")]
pub struct ClassError(#[from] JoinError);

struct Lesson {
    model: String,
    lab: Option<String>,
    rounds: NonZeroU32,
    ask_every: Duration,
}

pub async fn prepare(
    host: &Host,
    scenario: &Scenario,
    accounts: &[Account],
) -> Result<Plan, PreflightError> {
    let first = accounts.first().ok_or(PreflightError::NoAccounts)?;
    let session = host
        .sign_in(first)
        .await
        .map_err(|source| PreflightError::SignIn {
            username: first.username.clone(),
            source,
        })?;
    let model = host
        .chat_model(&session)
        .await
        .map_err(PreflightError::Model)?;
    let lab = match &scenario.lab {
        None => LabPlan::Off,
        Some(lab) => probe_lab(host, &session, &lab.id, &model).await?,
    };
    Ok(Plan { model, lab })
}

async fn probe_lab(
    host: &Host,
    session: &Session,
    id: &str,
    model: &str,
) -> Result<LabPlan, PreflightError> {
    let checked = match host.open_lab(session, id).await {
        Ok(token) => host.ask_lab(&token, model).await.map(|_| ()),
        Err(failure) => Err(failure),
    };
    match checked {
        Ok(()) => Ok(LabPlan::Open { id: id.to_owned() }),
        Err(failure) => match failure.absent_route() {
            Some(path) => Ok(LabPlan::Absent { path }),
            None => Err(PreflightError::Lab(failure)),
        },
    }
}

pub async fn run(
    host: Arc<Host>,
    scenario: &Scenario,
    accounts: Vec<Account>,
    plan: &Plan,
) -> Result<Vec<Sample>, ClassError> {
    let lesson = Arc::new(Lesson {
        model: plan.model.clone(),
        lab: match &plan.lab {
            LabPlan::Open { id } => Some(id.clone()),
            LabPlan::Off | LabPlan::Absent { .. } => None,
        },
        rounds: scenario.rounds,
        ask_every: scenario.ask_every_seconds.duration(),
    });
    let ramp = scenario.ramp_seconds.duration();
    let opening = Instant::now();
    let mut students = JoinSet::new();
    for (seat, account) in (0..).zip(accounts) {
        let arrives = arrival(opening, ramp, seat, scenario.class_size);
        students.spawn(attend(
            Arc::clone(&host),
            Arc::clone(&lesson),
            account,
            arrives,
        ));
    }
    let mut samples = Vec::new();
    while let Some(attended) = students.join_next().await {
        samples.extend(attended?);
    }
    Ok(samples)
}

async fn attend(
    host: Arc<Host>,
    lesson: Arc<Lesson>,
    account: Account,
    arrives: Instant,
) -> Vec<Sample> {
    tokio::time::sleep_until(arrives).await;
    let mut samples = Vec::new();
    let signing_in = Instant::now();
    let session = host.sign_in(&account).await;
    samples.push(Sample::timed(Flow::SignIn, signing_in, session.as_ref()));
    let Ok(session) = session else {
        return samples;
    };
    let token = match &lesson.lab {
        Some(id) => {
            let opening = Instant::now();
            let token = host.open_lab(&session, id).await;
            samples.push(Sample::timed(Flow::LabOpen, opening, token.as_ref()));
            token.ok()
        }
        None => None,
    };
    let seated = Instant::now();
    for round in 0..lesson.rounds.get() {
        tokio::time::sleep_until(round_start(seated, lesson.ask_every, round)).await;
        samples.push(Sample::answered(
            Flow::Chat,
            host.ask(&session, &lesson.model).await,
        ));
        if let Some(token) = &token {
            samples.push(Sample::answered(
                Flow::LabCall,
                host.ask_lab(token, &lesson.model).await,
            ));
        }
    }
    samples
}

fn arrival(opening: Instant, ramp: Duration, seat: u32, class_size: NonZeroU32) -> Instant {
    ramp.checked_mul(seat)
        .and_then(|spread| spread.checked_div(class_size.get()))
        .and_then(|delay| opening.checked_add(delay))
        .unwrap_or(opening)
}

fn round_start(seated: Instant, every: Duration, round: u32) -> Instant {
    every
        .checked_mul(round)
        .and_then(|delay| seated.checked_add(delay))
        .unwrap_or(seated)
}

impl Sample {
    fn timed<T>(flow: Flow, since: Instant, outcome: Result<&T, &Failure>) -> Self {
        Self {
            flow,
            outcome: outcome
                .map(|_| Timing {
                    total: since.elapsed(),
                    first_token: None,
                    queue_wait: None,
                })
                .map_err(ToString::to_string),
        }
    }

    fn answered(flow: Flow, outcome: Result<Answer, Failure>) -> Self {
        Self {
            flow,
            outcome: outcome
                .map(|answer| Timing {
                    total: answer.total,
                    first_token: Some(answer.first_token),
                    queue_wait: answer.queue_wait,
                })
                .map_err(|failure| failure.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::num::NonZeroU32;
    use std::time::Duration;

    use tokio::time::Instant;

    use super::{arrival, round_start};

    #[test]
    fn spreads_arrivals_evenly_across_the_ramp() -> Result<(), Box<dyn Error>> {
        let class = NonZeroU32::new(60).ok_or("sixty is not zero")?;
        let ramp = Duration::from_secs(30);
        let opening = Instant::now();
        let delay = |seat| arrival(opening, ramp, seat, class).duration_since(opening);

        assert_eq!(delay(0), Duration::ZERO);
        assert_eq!(delay(30), Duration::from_secs(15));
        assert_eq!(delay(59), Duration::from_millis(29_500));
        Ok(())
    }

    #[test]
    fn asks_on_a_fixed_cadence_from_the_moment_the_student_sits_down() {
        let seated = Instant::now();

        let third = round_start(seated, Duration::from_secs(60), 2);

        assert_eq!(third.duration_since(seated), Duration::from_secs(120));
    }
}
