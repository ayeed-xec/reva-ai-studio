use std::error::Error;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::Value;
use sqlx::PgPool;
use studio_auth::persona::Persona::{Admin, Faculty};
use studio_db::store;
use studio_monitoring::Monitoring;
use studio_plugin::Plugin;
use studio_ports::fakes::{RecordedMetrics, ScriptedInference};
use studio_ports::metrics::{PodGpuMemory, PodName};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::{Host, TestResult, host};

const GIB_HOUR: f64 = 1_073_741_824.0;

struct Usage {
    host: Host,
    metrics: Arc<RecordedMetrics>,
    admin: String,
}

async fn usage() -> Result<Usage, Box<dyn Error>> {
    let metrics = Arc::new(RecordedMetrics::new());
    let monitoring = Monitoring::new(
        metrics.clone(),
        Arc::new(ScriptedInference::new()),
        Vec::new(),
    );
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(monitoring)];
    let host = host(plugins).await?;
    let admin = host.sign_in(Admin).await?;
    seed_slices(host.pool()).await?;
    Ok(Usage {
        host,
        metrics,
        admin,
    })
}

impl Usage {
    async fn get(&self, path: &str) -> Result<Value, Box<dyn Error>> {
        let answer = self
            .host
            .send_as(&self.admin, Method::GET, path, None)
            .await?;
        assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.text);
        answer.json()
    }
}

fn at(text: &str) -> Result<OffsetDateTime, time::error::Parse> {
    OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
}

async fn seed_slices(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO booking_slices (id, node, gpu_index, mig_instance, size_gb, pool, resource,
                                     purpose, bookable, in_service, created_at, updated_at)
         VALUES ('W2G0', 'worker-2', 0, NULL, 96, 'researcher', 'nvidia.com/gpu', 'research', true, true, now(), now()),
                ('W1G0A', 'worker-1', 0, 1, 48, 'student', 'nvidia.com/mig-2g.48gb', 'teaching', true, true, now(), now())",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn person(pool: &PgPool, name: &str, batch: Option<&str>) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    let email = format!("{}@reva.edu.in", name.to_lowercase());
    sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(name)
        .bind(&email)
        .execute(pool)
        .await?;
    if let Some(batch) = batch {
        let cohort = Uuid::now_v7();
        sqlx::query("INSERT INTO people_cohorts (id, name, year_of_study) VALUES ($1, $2, 1)")
            .bind(cohort)
            .bind(batch)
            .execute(pool)
            .await?;
        sqlx::query(
            "INSERT INTO people_enrolments (id, cohort_id, roll_number, display_name, email)
             VALUES ($1, $2, 'R1', $3, $4)",
        )
        .bind(Uuid::now_v7())
        .bind(cohort)
        .bind(name)
        .bind(&email)
        .execute(pool)
        .await?;
    }
    Ok(id)
}

struct Booked<'a> {
    user: Uuid,
    slice: &'a str,
    state: &'a str,
    slot: (&'a str, &'a str),
    session: Option<(&'a str, Option<&'a str>)>,
}

async fn book(pool: &PgPool, booked: Booked<'_>) -> Result<Uuid, Box<dyn Error>> {
    let id = Uuid::now_v7();
    let (started, ended) = match booked.session {
        Some((started, ended)) => (Some(at(started)?), ended.map(at).transpose()?),
        None => (None, None),
    };
    let minutes = matches!(booked.state, "completed" | "reclaimed").then_some(60);
    sqlx::query(
        "INSERT INTO booking_bookings (id, user_id, pool, state, slice_id, starts_at, ends_at,
                                       checked_in_at, session_started_at, ended_at, minutes_held,
                                       created_at, updated_at)
         VALUES ($1, $2, 'researcher', $3::booking_state, $4, $5, $6, $7, $7, $8, $9, now(), now())",
    )
    .bind(id)
    .bind(booked.user)
    .bind(booked.state)
    .bind(booked.slice)
    .bind(at(booked.slot.0)?)
    .bind(at(booked.slot.1)?)
    .bind(started)
    .bind(ended)
    .bind(minutes)
    .execute(pool)
    .await?;
    Ok(id)
}

fn limits(resource: &str) -> Value {
    serde_json::json!({ "spec": { "template": { "spec": { "containers": [
        { "resources": { "limits": { "memory": "16Gi", resource: "1" } } }
    ] } } } })
}

async fn class_run(
    pool: &PgPool,
    owner: Uuid,
    admitted: Option<&str>,
    finished: Option<&str>,
) -> Result<(), Box<dyn Error>> {
    let state = match (admitted, finished) {
        (None, _) => "waiting",
        (Some(_), None) => "running",
        (Some(_), Some(_)) => "succeeded",
    };
    sqlx::query(
        "INSERT INTO finetune_runs (id, owner_id, booking_id, name, template, base_model, dataset,
                                    lora_rank, epochs, namespace, job_spec, state, started_at,
                                    finished_at, reserved_mib, class_slice, admitted_at)
         VALUES ($1, $2, NULL, 'run', 'lora', 'llama', 'set', 8, 1, 'reva-finetune', $3,
                 $4::finetune_run_state, $5, $6, 4096, $7, $8)",
    )
    .bind(Uuid::now_v7())
    .bind(owner)
    .bind(admitted.map(|_| limits("nvidia.com/mig-1g.24gb")))
    .bind(state)
    .bind(at("2026-11-30T05:00:00Z")?)
    .bind(finished.map(at).transpose()?)
    .bind(admitted.map(|_| 0_i16))
    .bind(admitted.map(at).transpose()?)
    .execute(pool)
    .await?;
    Ok(())
}

async fn aidaptiv_run(pool: &PgPool, owner: Uuid, started: &str) -> Result<(), Box<dyn Error>> {
    sqlx::query(
        "INSERT INTO finetune_runs (id, owner_id, booking_id, name, template, base_model, dataset,
                                    lora_rank, epochs, namespace, job_spec, state, started_at,
                                    engine, offload_claim)
         VALUES ($1, $2, NULL, 'run', 'full', 'llama', 'set', 8, 1, 'reva-finetune', $3,
                 'running', $4, 'aidaptiv', 'aidaptiv-slot-1')",
    )
    .bind(Uuid::now_v7())
    .bind(owner)
    .bind(limits("nvidia.com/gpu"))
    .bind(at(started)?)
    .execute(pool)
    .await?;
    Ok(())
}

fn row<'a>(report: &'a Value, name: &str) -> Result<&'a Value, Box<dyn Error>> {
    report["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["name"] == name))
        .ok_or_else(|| format!("{name} is not in the report: {report}").into())
}

#[tokio::test]
async fn usage_is_split_by_person_and_gpu_counting_overlaps_and_open_runs_up_to_now() -> TestResult
{
    let usage = usage().await?;
    let pool = usage.host.pool();
    let asha = person(pool, "Asha", Some("BTech AI 2026")).await?;
    let bhanu = person(pool, "Bhanu", None).await?;
    let chitra = person(pool, "Chitra", None).await?;
    let idle = person(pool, "Idle", None).await?;
    book(
        pool,
        Booked {
            user: asha,
            slice: "W2G0",
            state: "completed",
            slot: ("2026-11-30T04:30:00Z", "2026-11-30T07:30:00Z"),
            session: Some(("2026-11-30T04:30:00Z", Some("2026-11-30T06:30:00Z"))),
        },
    )
    .await?;
    class_run(
        pool,
        asha,
        Some("2026-11-30T05:30:00Z"),
        Some("2026-11-30T06:00:00Z"),
    )
    .await?;
    book(
        pool,
        Booked {
            user: bhanu,
            slice: "W1G0A",
            state: "active",
            slot: ("2026-12-01T08:00:00Z", "2026-12-01T12:00:00Z"),
            session: Some(("2026-12-01T08:00:00Z", None)),
        },
    )
    .await?;
    aidaptiv_run(pool, chitra, "2026-12-01T07:00:00Z").await?;
    book(
        pool,
        Booked {
            user: idle,
            slice: "W2G0",
            state: "released",
            slot: ("2026-11-30T10:00:00Z", "2026-11-30T11:00:00Z"),
            session: None,
        },
    )
    .await?;
    class_run(pool, idle, None, None).await?;

    let report = usage
        .get("/api/monitoring/usage?from=2026-11-30&to=2026-12-01&bucket=day")
        .await?;

    assert_eq!(report["people"], 3);
    assert_eq!(report["gpu_hours"], 5.5);
    assert_eq!(report["sessions"], 4);
    let asha_row = row(&report, "Asha")?;
    assert_eq!(asha_row["gpu_hours"]["gpu"], 2.0);
    assert_eq!(asha_row["gpu_hours"]["mig-1g.24gb"], 0.5);
    assert_eq!(asha_row["total_gpu_hours"], 2.5);
    assert_eq!(asha_row["sessions"], 2);
    assert_eq!(asha_row["role"], "student");
    assert_eq!(asha_row["batches"], "BTech AI 2026");
    assert_eq!(asha_row["email"], "asha@reva.edu.in");
    assert_eq!(asha_row["last_used_at"], "2026-11-30T06:30:00Z");
    assert_eq!(row(&report, "Bhanu")?["gpu_hours"]["mig-2g.48gb"], 1.0);
    assert_eq!(
        row(&report, "Bhanu")?["last_used_at"],
        "2026-12-01T09:00:00Z"
    );
    assert_eq!(row(&report, "Chitra")?["gpu_hours"]["aidaptiv"], 2.0);
    assert_eq!(report["rows"][0]["name"], "Asha");
    assert_eq!(
        report["series"],
        serde_json::json!([
            { "start": "2026-11-30", "gpu_hours": 2.5, "people": 1 },
            { "start": "2026-12-01", "gpu_hours": 3.0, "people": 2 },
        ])
    );

    let with_a_quiet_day = usage
        .get("/api/monitoring/usage?from=2026-11-29&to=2026-11-30&bucket=day")
        .await?;
    assert_eq!(
        with_a_quiet_day["series"],
        serde_json::json!([
            { "start": "2026-11-29", "gpu_hours": 0.0, "people": 0 },
            { "start": "2026-11-30", "gpu_hours": 2.5, "people": 1 },
        ])
    );

    usage.host.clock.advance(Duration::HOUR);
    let later = usage
        .get("/api/monitoring/usage?from=2026-11-30&to=2026-12-01")
        .await?;
    assert_eq!(later["gpu_hours"], 7.5);
    Ok(())
}

#[tokio::test]
async fn a_session_across_india_midnight_is_split_at_the_period_edges() -> TestResult {
    let usage = usage().await?;
    let pool = usage.host.pool();
    let dana = person(pool, "Dana", None).await?;
    book(
        pool,
        Booked {
            user: dana,
            slice: "W2G0",
            state: "completed",
            slot: ("2026-11-29T17:30:00Z", "2026-11-29T19:30:00Z"),
            session: Some(("2026-11-29T17:30:00Z", Some("2026-11-29T19:30:00Z"))),
        },
    )
    .await?;

    let before = usage
        .get("/api/monitoring/usage?from=2026-11-29&to=2026-11-29")
        .await?;
    let after = usage
        .get("/api/monitoring/usage?from=2026-11-30&to=2026-11-30")
        .await?;
    let outside = usage
        .get("/api/monitoring/usage?from=2026-11-28&to=2026-11-28")
        .await?;
    let weekly = usage
        .get("/api/monitoring/usage?from=2026-11-29&to=2026-11-30&bucket=week")
        .await?;

    assert_eq!(before["gpu_hours"], 1.0);
    assert_eq!(after["gpu_hours"], 1.0);
    assert_eq!(after["rows"][0]["last_used_at"], "2026-11-29T19:30:00Z");
    assert_eq!(outside["people"], 0);
    assert_eq!(
        weekly["series"],
        serde_json::json!([
            { "start": "2026-11-23", "gpu_hours": 1.0, "people": 1 },
            { "start": "2026-11-30", "gpu_hours": 1.0, "people": 1 },
        ])
    );
    Ok(())
}

#[tokio::test]
async fn a_backwards_range_is_refused() -> TestResult {
    let usage = usage().await?;

    let answer = usage
        .host
        .send_as(
            &usage.admin,
            Method::GET,
            "/api/monitoring/usage?from=2026-12-01&to=2026-11-01",
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.json()?["code"], "invalid_usage_range");
    Ok(())
}

#[tokio::test]
async fn only_holders_of_the_usage_permission_see_who_used_the_gpus() -> TestResult {
    let usage = usage().await?;
    let faculty = usage.host.sign_in(Faculty).await?;

    for path in [
        "/api/monitoring/usage",
        "/api/monitoring/usage/export",
        "/api/monitoring/usage/unattributed",
    ] {
        let refused = usage
            .host
            .send_as(&faculty, Method::GET, path, None)
            .await?;
        let allowed = usage
            .host
            .send_as(&usage.admin, Method::GET, path, None)
            .await?;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(allowed.status, StatusCode::OK, "{path}: {}", allowed.text);
    }
    let granted: Vec<String> = sqlx::query_scalar(
        "SELECT roles.key FROM role_permissions JOIN roles ON roles.id = role_permissions.role_id
         WHERE permission = 'monitoring.view_usage'",
    )
    .fetch_all(usage.host.pool())
    .await?;
    assert_eq!(granted, ["admin"]);
    Ok(())
}

#[tokio::test]
async fn an_export_is_a_csv_of_the_table_and_is_in_the_audit_log() -> TestResult {
    let usage = usage().await?;
    let pool = usage.host.pool();
    let asha = person(pool, "Asha", Some("BTech AI 2026")).await?;
    book(
        pool,
        Booked {
            user: asha,
            slice: "W2G0",
            state: "completed",
            slot: ("2026-11-30T04:30:00Z", "2026-11-30T07:30:00Z"),
            session: Some(("2026-11-30T04:30:00Z", Some("2026-11-30T06:30:00Z"))),
        },
    )
    .await?;

    let answer = usage
        .host
        .send_as(
            &usage.admin,
            Method::GET,
            "/api/monitoring/usage/export?from=2026-11-30&to=2026-11-30",
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    let mut lines = answer.text.lines();
    assert_eq!(
        lines.next(),
        Some(
            "person_id,name,email,role,batches,gpu_hours_gpu,total_gpu_hours,sessions,last_used_at"
        )
    );
    assert_eq!(
        lines.next(),
        Some(
            format!(
                "{asha},Asha,asha@reva.edu.in,student,BTech AI 2026,2.00,2.00,1,2026-11-30T06:30:00Z"
            )
            .as_str()
        )
    );
    let audit = store::audit_by_request(pool, answer.request_id()?).await?;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].path, "/api/monitoring/usage/export");
    assert_eq!(audit[0].plugin.as_deref(), Some("monitoring"));
    assert_eq!(audit[0].status, Some(200));
    assert!(audit[0].actor.is_some());
    Ok(())
}

#[tokio::test]
async fn the_unattributed_panel_leaves_out_pods_the_studio_started() -> TestResult {
    let usage = usage().await?;
    let pod = |namespace: &str, name: &str, gib_hours: f64| PodGpuMemory {
        pod: PodName {
            namespace: namespace.to_owned(),
            pod: name.to_owned(),
            container: None,
        },
        byte_hours: gib_hours * GIB_HOUR,
    };
    usage.metrics.record_pod_gpu_memory([
        pod("reva-inference", "student-llm-5d9f7-x2k9q", 900.0),
        pod("reva-finetune", "finetune-class-gpu-0-abcde", 50.0),
        pod("reva-finetune", "aidaptiv-test-researcher", 120.0),
        pod("default", "notebook-scratch", 400.0),
    ]);

    let board = usage.get("/api/monitoring/usage/unattributed").await?;

    assert_eq!(board["window_days"], 10);
    assert_eq!(board["problem"], Value::Null);
    assert_eq!(
        board["pods"],
        serde_json::json!([
            { "namespace": "default", "pod": "notebook-scratch", "memory_byte_hours": 400.0 * GIB_HOUR },
            { "namespace": "reva-finetune", "pod": "aidaptiv-test-researcher", "memory_byte_hours": 120.0 * GIB_HOUR },
        ])
    );
    Ok(())
}
