use std::path::Path;

use axum::http::{Method, StatusCode};
use studio_db::TestDb;
use studio_finetune::booking::{BookingId, Bookings};
use studio_plugin::UserId;
use studio_ports::roster::BatchId;
use studio_server::adapters::{OneDriveLink, Ports, optional_plugins, placement};
use studio_server::bookings::PgBookings;
use studio_server::config::Config;
use studio_server::registry::{self, Registry};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::{TestResult, caller, host};

const BASE: &str = r#"
    [server]
    listen = "127.0.0.1:8080"
    metrics_listen = "127.0.0.1:9464"
    public_url = "https://studio.example.org"

    [database]
    url_file = "/etc/reva-studio/database_url"

    [identity]
    adapter = "local"

    [inference]
    adapter = "fake"

    [metrics]
    adapter = "fake"

    [blobs]
    adapter = "fake"
"#;

const SECTIONS: &str = r#"
    [plugins]
    enabled = ["grading", "booking", "finetune"]

    [compute]
    adapter = "fake"
    namespaces = ["reva-finetune", "reva-sessions"]

    [grading]
    adapter = "fake"

    [grants]
    adapter = "fake"
    student_minutes = 600
    researcher_minutes = 1200

    [booking]
    utc_offset = "+05:30"
    days_ahead = 3
    reconcile_namespaces = ["reva-sessions"]
    slices = [
        { id = "R1", node = "gpu-node-a", gpu = 0, mig_instance = 1, size_gb = 48, pool = "researcher", resource = "nvidia.com/mig-2g.48gb", purpose = "Researcher sessions", bookable = true },
    ]

    [booking.researcher]
    opens_hour = 8
    closes_hour = 20
    slot_hours = 4

    [booking.sessions]
    namespace = "reva-sessions"
    image = "registry.example.org/reva/gpu-session:1"
    command = ["start-session"]
    memory_mib = 16384
    stop_grace_seconds = 120

    [finetune]
    namespace = "reva-finetune"
    trainer_image = "registry.example.org/reva/trainer:2026.11"
    trainer_command = ["python", "-m", "reva_train"]
    artefact_root = "/artefacts/finetune"
    memory_mib = 16384
    models = [
        { id = "Qwen/Qwen2.5-0.5B", label = "Qwen2.5 0.5B", parameters_millions = 494 },
    ]
"#;

fn parse(text: &str) -> Result<Config, Box<dyn std::error::Error>> {
    Ok(Config::parse(text, Path::new("studio.toml"))?)
}

#[tokio::test]
async fn enables_grading_booking_and_finetune_against_fakes() -> TestResult {
    let mut config = parse(&format!("{BASE}{SECTIONS}"))?;
    let database = TestDb::new().await?;
    let ports = Ports::from_config(
        config.inference.as_ref(),
        config.metrics.as_ref(),
        &config.blobs,
        &config.notifications,
        database.db().pool(),
    )?;
    let mut available = registry::compiled_in(&ports, Vec::new())?;
    available.extend(optional_plugins(
        &mut config,
        &ports,
        database.db().pool(),
        OneDriveLink::default(),
    )?);
    let registry = Registry::enabled(available, &config.plugins.enabled)?;
    assert_eq!(
        registry.ids().collect::<Vec<_>>(),
        ["grading", "booking", "finetune"]
    );

    let mut config = parse(&format!("{BASE}{SECTIONS}"))?;
    let host = host(optional_plugins(
        &mut config,
        &ports,
        database.db().pool(),
        OneDriveLink::default(),
    )?)
    .await?;

    let grading = host
        .send(
            Method::GET,
            "/api/grading/my/assignments",
            Some(caller(&[studio_grading::SUBMIT])),
            None,
        )
        .await?;
    let booking = host
        .send(
            Method::GET,
            "/api/booking/researcher/board",
            Some(caller(&[studio_booking::BOOK_RESEARCHER_SLICE])),
            None,
        )
        .await?;
    let finetune = host
        .send(
            Method::GET,
            "/api/finetune/runs",
            Some(caller(&[studio_finetune::RUN])),
            None,
        )
        .await?;

    assert_eq!(grading.status, StatusCode::OK, "{}", grading.text);
    assert_eq!(booking.status, StatusCode::OK, "{}", booking.text);
    assert_eq!(finetune.status, StatusCode::OK, "{}", finetune.text);
    Ok(())
}

#[tokio::test]
async fn an_existing_configuration_without_the_new_sections_still_parses_and_loads_nothing()
-> TestResult {
    let mut config = parse(BASE)?;
    let database = TestDb::new().await?;
    let ports = Ports::from_config(
        config.inference.as_ref(),
        config.metrics.as_ref(),
        &config.blobs,
        &config.notifications,
        database.db().pool(),
    )?;

    let plugins = optional_plugins(
        &mut config,
        &ports,
        database.db().pool(),
        OneDriveLink::default(),
    )?;

    assert_eq!(plugins.len(), 0);
    Ok(())
}

#[tokio::test]
async fn names_the_missing_section_when_a_plugin_is_enabled_without_it() -> TestResult {
    let database = TestDb::new().await?;
    for (plugin, section) in [
        ("grading", "grading"),
        ("booking", "compute"),
        ("finetune", "compute"),
    ] {
        let mut config = parse(&format!("{BASE}\n[plugins]\nenabled = [\"{plugin}\"]\n"))?;
        let ports = Ports::from_config(
            config.inference.as_ref(),
            config.metrics.as_ref(),
            &config.blobs,
            &config.notifications,
            database.db().pool(),
        )?;

        let refused = optional_plugins(
            &mut config,
            &ports,
            database.db().pool(),
            OneDriveLink::default(),
        )
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

        assert!(
            refused.contains(&format!("enables plugin {plugin}"))
                && refused.contains(&format!("[{section}]")),
            "{refused}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn reads_only_confirmed_or_active_bookings_inside_their_slot() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let holder = Uuid::now_v7();
    let now = OffsetDateTime::now_utc();
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, 'Fixture')")
        .bind(holder)
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO booking_slices (id, node, gpu_index, mig_instance, size_gb, pool, resource, purpose, bookable, in_service, created_at, updated_at) \
         VALUES ('S1', 'gpu-node-b', 1, 2, 24, 'student'::booking_pool, 'nvidia.com/mig-2g.24gb', 'Student bookings', true, true, $1, $1)",
    )
    .bind(now)
    .execute(pool)
    .await?;
    let live = Uuid::now_v7();
    let cancelled = Uuid::now_v7();
    for (id, state, from, until) in [
        (live, "confirmed", -30, 90),
        (cancelled, "cancelled", 120, 240),
    ] {
        sqlx::query(
            "INSERT INTO booking_bookings (id, user_id, pool, state, slice_id, starts_at, ends_at, created_at, updated_at) \
             VALUES ($1, $2, 'student'::booking_pool, $3::booking_state, 'S1', $4, $5, $6, $6)",
        )
        .bind(id)
        .bind(holder)
        .bind(state)
        .bind(now + Duration::minutes(from))
        .bind(now + Duration::minutes(until))
        .bind(now)
        .execute(pool)
        .await?;
    }
    let bookings = PgBookings::new(pool.clone());

    let found = bookings.booking(BookingId::from_uuid(live)).await?;
    let hidden = bookings.booking(BookingId::from_uuid(cancelled)).await?;
    let active = bookings.active_for(UserId::from_uuid(holder), now).await?;

    let found = found.ok_or("the confirmed booking was not found")?;
    assert_eq!(found.slice.label, "S1");
    assert_eq!(found.slice.device.mig_instance, Some(2));
    assert_eq!(found.slice.memory_gib.get(), 24);
    assert_eq!(hidden, None);
    assert_eq!(active, [found]);
    Ok(())
}

#[tokio::test]
async fn the_host_reads_class_lists_from_the_people_records() -> TestResult {
    let config = parse(BASE)?;
    let database = TestDb::new().await?;
    let ports = Ports::from_config(
        config.inference.as_ref(),
        config.metrics.as_ref(),
        &config.blobs,
        &config.notifications,
        database.db().pool(),
    )?;

    let students = ports
        .roster
        .students_of(BatchId::from_uuid(Uuid::now_v7()))
        .await?;

    assert_eq!(students, []);
    Ok(())
}

async fn workload_problem(text: &str) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let config = parse(text)?;
    let database = TestDb::new().await?;
    let mut ports = Ports::from_config(
        config.inference.as_ref(),
        config.metrics.as_ref(),
        &config.blobs,
        &config.notifications,
        database.db().pool(),
    )?;
    ports.placement = placement(config.compute.as_ref())?;
    let host = host(registry::compiled_in(&ports, Vec::new())?).await?;
    let board = host
        .send(
            Method::GET,
            "/api/monitoring/workloads",
            Some(caller(&[studio_monitoring::VIEW])),
            None,
        )
        .await?;
    assert_eq!(board.status, StatusCode::OK, "{}", board.text);
    let body: serde_json::Value = serde_json::from_str(&board.text)?;
    Ok(body["problem"].clone())
}

#[tokio::test]
async fn monitoring_places_workloads_through_the_compute_connection() -> TestResult {
    let problem = workload_problem(&format!("{BASE}{SECTIONS}")).await?;

    assert_eq!(problem, serde_json::Value::Null);
    Ok(())
}

#[tokio::test]
async fn monitoring_names_the_missing_compute_section() -> TestResult {
    let problem = workload_problem(BASE).await?;

    assert!(
        problem
            .as_str()
            .is_some_and(|text| text.contains("cluster connection, which is not set up")),
        "{problem}"
    );
    Ok(())
}

#[tokio::test]
async fn enables_kaggle_with_the_default_kaggle_addresses() -> TestResult {
    let mut config = parse(&format!(
        "{BASE}\n[plugins]\nenabled = [\"kaggle\"]\n\n[kaggle]\nmax_output_mib = 64\n"
    ))?;
    let database = TestDb::new().await?;
    let ports = Ports::from_config(
        config.inference.as_ref(),
        config.metrics.as_ref(),
        &config.blobs,
        &config.notifications,
        database.db().pool(),
    )?;
    let plugins = optional_plugins(
        &mut config,
        &ports,
        database.db().pool(),
        OneDriveLink::default(),
    )?;
    let ids: Vec<&str> = plugins.iter().map(|plugin| plugin.id()).collect();
    assert_eq!(ids, ["kaggle"]);
    let kaggle = plugins.first().ok_or("no plugin")?;
    let keys: Vec<&str> = kaggle.policies().iter().map(|field| field.key).collect();
    assert_eq!(keys, ["kaggle.import", "kaggle.gpu_runs"]);

    let host = host(plugins).await?;
    let account = host
        .send(
            Method::GET,
            "/api/kaggle/account",
            Some(caller(&[studio_kaggle::USE])),
            None,
        )
        .await?;
    assert_eq!(account.status, StatusCode::OK);
    let runs = host
        .send(
            Method::GET,
            "/api/kaggle/runs",
            Some(caller(&[studio_kaggle::USE])),
            None,
        )
        .await?;
    assert_eq!(runs.status, StatusCode::FORBIDDEN);
    Ok(())
}
