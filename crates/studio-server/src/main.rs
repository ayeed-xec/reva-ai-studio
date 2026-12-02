#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use studio_db::Db;
use studio_observability::Metrics;
use studio_plugin::{Clock, EventBus, PluginState, SystemClock};
use studio_server::adapters::{self, Ports};
use studio_server::config::Config;
use studio_server::identity;
use studio_server::registry::{self, Registry};
use studio_server::runner::JobRunner;
use studio_server::{HostState, router};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

const DEFAULT_CONFIG: &str = "/etc/reva-studio/studio.toml";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .json()
        .with_current_span(true)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config_path = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from(DEFAULT_CONFIG), PathBuf::from);
    let mut config = Config::load(&config_path)?;

    let db = Db::connect(
        &config.database.read_url()?,
        config.database.max_connections,
    )
    .await
    .context("could not connect to the database named in database.url_file")?;
    db.migrate().await?;

    let ports = Ports::from_config(
        &config.inference,
        &config.metrics,
        &config.blobs,
        &config.notifications,
    )?;
    let optional = adapters::optional_plugins(&mut config, &ports, db.pool())?;
    let auth = identity::sign_in(
        config.identity,
        &config.server.public_url,
        db.pool().clone(),
    )
    .await?;
    let gpus = adapters::gpu_devices(&config.monitoring.gpus)?;
    let mut available = registry::compiled_in(&ports, gpus)?;
    available.extend(optional);
    let registry = Registry::enabled(available, &config.plugins.enabled)?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let state = PluginState::new(db, EventBus::new(registry.subscriptions()), clock);
    let metrics = Arc::new(Metrics::new()?);
    let host = HostState::new(state.clone(), Arc::clone(&metrics), &registry);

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
        let result = shutdown_signal().await;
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
    tracing::info!("studio-server stopped");
    Ok(())
}

async fn stopped(mut stopping: watch::Receiver<bool>) {
    if stopping.wait_for(|stop| *stop).await.is_err() {
        tracing::warn!("the shutdown signal was lost; stopping now");
    }
}

async fn shutdown_signal() -> anyhow::Result<()> {
    let mut terminate = signal(SignalKind::terminate()).context("could not listen for SIGTERM")?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result.context("could not listen for Ctrl-C")?,
        _ = terminate.recv() => {}
    }
    Ok(())
}
