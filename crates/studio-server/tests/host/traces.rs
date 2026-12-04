use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use studio_auth::persona::Persona;
use studio_ports::traces::{ModelTrace, ModelTraces};
use studio_server::adapters::with_people;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::support::{TestResult, host};

const EMAIL: &str = "asha.rao@reva.edu.in";
const BATCH: &str = "BTech CSE 2024 A";

struct Collected {
    on: bool,
    traces: Mutex<Vec<ModelTrace>>,
}

impl ModelTraces for Collected {
    fn enabled(&self) -> bool {
        self.on
    }

    fn captures_content(&self) -> bool {
        false
    }

    fn record(&self, trace: ModelTrace) {
        self.traces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(trace);
    }
}

fn call_by(user: Uuid) -> ModelTrace {
    ModelTrace {
        id: Uuid::now_v7(),
        user,
        role: None,
        cohort: None,
        source: "chat".to_owned(),
        kind: "chat".to_owned(),
        model: "class-chat".to_owned(),
        tier: None,
        at: OffsetDateTime::now_utc(),
        duration: Duration::from_millis(40),
        queue_wait: Duration::ZERO,
        first_token: None,
        prompt_tokens: 3,
        completion_tokens: 2,
        outcome: "completed".to_owned(),
        error: None,
        attachments: Vec::new(),
        prompt: None,
        completion: None,
    }
}

#[tokio::test]
async fn a_traced_call_carries_the_role_and_batch_of_who_asked() -> TestResult {
    let host = host(Vec::new()).await?;
    host.sign_in(Persona::Student).await?;
    let pool = host.pool();
    let (student,): (Uuid,) = sqlx::query_as("SELECT user_id FROM role_assignments LIMIT 1")
        .fetch_one(pool)
        .await?;
    sqlx::query("UPDATE users SET email = $2 WHERE id = $1")
        .bind(student)
        .bind(EMAIL)
        .execute(pool)
        .await?;
    let cohort = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people_cohorts (id, name, programme, year_of_study) VALUES ($1, $2, 'BTech CSE', 2)",
    )
    .bind(cohort)
    .bind(BATCH)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO people_enrolments (id, cohort_id, roll_number, display_name, email) VALUES ($1, $2, 'R24CS001', 'Asha Rao', $3)",
    )
    .bind(Uuid::now_v7())
    .bind(cohort)
    .bind(EMAIL)
    .execute(pool)
    .await?;
    let sink = Arc::new(Collected {
        on: true,
        traces: Mutex::new(Vec::new()),
    });
    let off = Arc::new(Collected {
        on: false,
        traces: Mutex::new(Vec::new()),
    });

    with_people(pool.clone(), sink.clone()).record(call_by(student));
    with_people(pool.clone(), off.clone()).record(call_by(student));
    let mut seen = Vec::new();
    for _ in 0..250 {
        seen = sink
            .traces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if !seen.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let traced = seen.first().ok_or("no trace arrived")?;
    assert_eq!(traced.user, student);
    assert_eq!(traced.role.as_deref(), Some("student"));
    assert_eq!(traced.cohort.as_deref(), Some(BATCH));
    assert!(
        off.traces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    );
    Ok(())
}
