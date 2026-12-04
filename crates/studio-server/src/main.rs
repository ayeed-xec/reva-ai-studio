#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::Context;
use studio_db::Db;
use studio_extensions::{Extensions, forward_grades_released, forward_lab_published};
use studio_observability::Metrics;
use studio_plugin::{Clock, EventBus, Features, PluginState, SystemClock};
use studio_server::config::Config;
use studio_server::runner::JobRunner;
use studio_server::settings::{self, Restart};
use studio_server::{HostState, router, startup};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

const DEFAULT_CONFIG: &str = "/etc/reva-studio/studio.toml";
const CHECK_CONFIG_FLAG: &str = "--check-config";
const RESTART_EXIT: u8 = 75;

#[tokio::main]
async fn main() -> anyhow::Result<ExitCode> {
    let Some(config_path) = config_to_serve()? else {
        return Ok(ExitCode::SUCCESS);
    };

    log_as_json();
    let mut config = Config::load(&config_path)?;

    let db = Db::connect(
        &config.database.read_url()?,
        config.database.max_connections,
    )
    .await
    .context("could not connect to the database named in database.url_file")?;
    db.migrate().await?;

    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let restart = Restart::new();
    let metrics = Arc::new(Metrics::new()?);
    let (registry, auth, settings) = startup::assemble(
        &mut config,
        &config_path,
        db.pool(),
        Arc::clone(&clock),
        restart.clone(),
        metrics.langfuse_dropped(),
    )
    .await?;
    let features = Features::new();
    let extensions = config
        .extensions
        .as_ref()
        .map(|extensions| {
            Extensions::from_config(
                extensions,
                db.pool().clone(),
                Arc::clone(&clock),
                config.server.public_url.clone(),
                registry.ids().map(str::to_owned).collect(),
                features.clone(),
            )
        })
        .transpose()
        .context("the [extensions] section of studio.toml could not be used")?;
    let subscriptions = registry
        .subscriptions()
        .into_iter()
        .chain(extensions.clone().map(forward_lab_published))
        .chain(extensions.clone().map(forward_grades_released));
    settings::features::load(
        db.pool(),
        &router::feature_list(&registry, extensions.as_ref()),
        &features,
    )
    .await
    .context("the saved feature switches could not be read")?;
    let state = PluginState::new(db, EventBus::new(subscriptions), clock).with_features(features);
    let host =
        HostState::new(state.clone(), Arc::clone(&metrics), &registry).with_settings(settings);
    let host = match extensions.clone() {
        Some(extensions) => host.with_extensions(extensions),
        None => host,
    };

    let api_listener = TcpListener::bind(config.server.listen)
        .await
        .with_context(|| format!("could not listen on {}", config.server.listen))?;
    let metrics_listener = TcpListener::bind(config.server.metrics_listen)
        .await
        .with_context(|| format!("could not listen on {}", config.server.metrics_listen))?;

    let (stop, stopping) = watch::channel(false);
    let runner = tokio::spawn(
        JobRunner::new(state, Arc::clone(&metrics), registry.jobs()).run(stopping.clone()),
    );
    let deliveries = extensions.map(|extensions| tokio::spawn(extensions.run(stopping.clone())));

    tracing::info!(
        listen = %config.server.listen,
        metrics_listen = %config.server.metrics_listen,
        plugins = ?registry.ids().collect::<Vec<_>>(),
        "studio-server started",
    );

    let app = router::build(&registry, host, auth, config.server.web_dir.as_deref());
    let api = axum::serve(api_listener, app).with_graceful_shutdown(stopped(stopping.clone()));
    let scrape = axum::serve(metrics_listener, router::metrics(metrics))
        .with_graceful_shutdown(stopped(stopping));
    let signalled = async {
        let result = shutdown_signal(&restart).await;
        stop.send_replace(true);
        result
    };

    let (api, scrape, signalled) = tokio::join!(api.into_future(), scrape.into_future(), signalled);
    api.context("the API listener failed")?;
    scrape.context("the metrics listener failed")?;
    signalled?;
    runner
        .await
        .context("the job runner stopped unexpectedly")?;
    if let Some(deliveries) = deliveries {
        deliveries
            .await
            .context("extension delivery stopped unexpectedly")?;
    }
    Ok(stopped_for(&restart))
}

fn config_to_serve() -> anyhow::Result<Option<PathBuf>> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let checking = first.as_deref() == Some(CHECK_CONFIG_FLAG.as_ref());
    let config_path = if checking { args.next() } else { first }
        .map_or_else(|| PathBuf::from(DEFAULT_CONFIG), PathBuf::from);
    if checking {
        startup::check_config(&config_path)?;
        println!("config OK");
        return Ok(None);
    }
    Ok(Some(config_path))
}

fn stopped_for(restart: &Restart) -> ExitCode {
    if restart.requested() {
        tracing::info!("studio-server stopped so that it starts again with the saved settings");
        ExitCode::from(RESTART_EXIT)
    } else {
        tracing::info!("studio-server stopped");
        ExitCode::SUCCESS
    }
}

fn log_as_json() {
    tracing_subscriber::fmt()
        .json()
        .with_current_span(true)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
}

async fn stopped(mut stopping: watch::Receiver<bool>) {
    if stopping.wait_for(|stop| *stop).await.is_err() {
        tracing::warn!("the shutdown signal was lost; stopping now");
    }
}

async fn shutdown_signal(restart: &Restart) -> anyhow::Result<()> {
    let mut terminate = signal(SignalKind::terminate()).context("could not listen for SIGTERM")?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result.context("could not listen for Ctrl-C")?,
        _ = terminate.recv() => {}
        () = restart.wait() => {}
    }
    Ok(())
}
