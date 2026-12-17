use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use studio_auth::config::IdentityConfig;
use studio_auth::http::AuthState;
use studio_auth::sealed::{SealedSecrets, SealingKey};
use studio_auth::secret::{SecretSource, SecretString};
use studio_datasets::EntraApp;
use studio_extensions::{InstallationSecrets, SigningKeys};
use studio_observability::IntCounter;
use studio_people::People;
use studio_plugin::Clock;
use studio_ports::traces::{ModelTraces, NoTraces};
use studio_ports::value::SecretText;

use crate::adapters::{self, OneDriveLink, Ports};
use crate::config::Config;
use crate::identity::{self, SignInSources};
use crate::live::{Clients, Live};
use crate::registry::{self, Registry};
use crate::settings::sign_in::{ActiveSignIn, SignInMode};
use crate::settings::{self, FromFile, Reconnect, Restart, Settings, Setup};

pub async fn assemble(
    config: &mut Config,
    config_path: &Path,
    pool: &PgPool,
    clock: Arc<dyn Clock>,
    restart: Restart,
    dropped_traces: IntCounter,
) -> anyhow::Result<(Registry, AuthState, Settings)> {
    let secrets: Arc<dyn SecretSource> = Arc::new(
        SealedSecrets::open(pool.clone(), &config.secret_store_key(config_path))
            .await
            .context("the secret store could not be opened")?,
    );
    let from_file = FromFile::of(config);
    settings::overlay(
        config,
        settings::connections::saved(pool, secrets.as_ref()).await?,
    );
    let saved_sign_in = settings::sign_in::active(pool, secrets.as_ref()).await?;
    let onedrive = OneDriveLink {
        app: entra_app(saved_sign_in.as_ref(), config.identity.as_ref()),
        secrets: Some(Arc::clone(&secrets)),
    };
    let from_file_langfuse = adapters::langfuse_settings(config.telemetry.langfuse.as_ref())?;
    let langfuse_settings = match settings::langfuse::saved(pool, secrets.as_ref()).await? {
        Some((saved, Some(secret))) => Some(settings::langfuse::effective(
            saved,
            SecretText::new(secret.expose()),
        )),
        Some((saved, None)) => {
            from_file_langfuse.map(|file| settings::langfuse::effective(saved, file.secret_key))
        }
        None => from_file_langfuse,
    };
    let langfuse = adapters::langfuse(langfuse_settings, dropped_traces)?;
    let (registry, clients) = registry(
        config,
        pool,
        onedrive,
        adapters::with_people(pool.clone(), langfuse.clone()),
    )?;
    let emergency_admin = config
        .emergency_admin
        .as_ref()
        .map(|admin| admin.username.clone());
    let auth = identity::start(
        SignInSources {
            file: config.identity.take(),
            emergency_admin: config.emergency_admin.take(),
            saved: saved_sign_in,
        },
        &config.server.public_url,
        pool.clone(),
        &registry.catalogue(),
    )
    .await?;
    let settings = Settings::new(Setup {
        auth: auth.clone(),
        secrets,
        pool: pool.clone(),
        clock,
        public_url: config.server.public_url.clone(),
        from_file,
        emergency_admin,
        restart,
        reconnect: Some(Reconnect {
            config_path: config_path.to_owned(),
            clients,
        }),
    })?
    .with_langfuse(langfuse);
    Ok((registry, auth, settings))
}

fn entra_app(saved: Option<&ActiveSignIn>, file: Option<&IdentityConfig>) -> Option<EntraApp> {
    match (saved, file) {
        (Some(saved), _) => match (
            &saved.settings.mode,
            &saved.settings.issuer,
            &saved.settings.client_id,
            &saved.client_secret,
        ) {
            (SignInMode::Entra, Some(issuer), Some(client_id), Some(secret)) => {
                EntraApp::from_issuer(issuer, client_id, SecretString::new(secret.expose()))
            }
            _ => None,
        },
        (None, Some(IdentityConfig::Oidc(oidc))) => {
            let secret = oidc.client_secret_file.read().ok()?;
            EntraApp::from_issuer(oidc.issuer.as_str(), &oidc.client_id, secret)
        }
        (None, _) => None,
    }
}

pub fn registry(
    config: &mut Config,
    pool: &PgPool,
    onedrive: OneDriveLink,
    traces: Arc<dyn ModelTraces>,
) -> anyhow::Result<(Registry, Clients)> {
    let mut ports = Ports::from_config(
        config.inference.as_ref(),
        config.metrics.as_ref(),
        &config.blobs,
        &config.notifications,
        pool,
    )?;
    ports.studio_url = Some(config.server.public_url.clone());
    ports.placement = adapters::placement(config.compute.as_ref())?;
    if let Some(placement) = &mut ports.placement {
        let compute = Live::new(Arc::clone(&placement.compute));
        placement.compute = Arc::new(compute.clone());
        ports.live.compute = Some(compute);
    }
    let people = if config.plugins.enabled.iter().any(|id| id == "clusterops") {
        People::with_cluster_access()
    } else {
        People::new()
    };
    ports.shares = adapters::share_names(config.booking.as_ref());
    ports.gpu_import =
        studio_planner::gpus::cluster::ClusterSource::from_config(config.gpu_import.as_ref())?;
    let optional = adapters::optional_plugins_and_models(config, &ports, pool, onedrive)?;
    let gpus = adapters::gpu_devices(&config.monitoring.gpus)?;
    let mut available = registry::compiled_in_with(
        &ports,
        gpus,
        people,
        optional.private,
        traces,
        optional.grader,
        optional.dataset_imports,
    )?;
    available.extend(optional.plugins);
    Ok((
        Registry::enabled(available, &config.plugins.enabled)?,
        ports.live,
    ))
}

pub fn check_config(path: &Path) -> anyhow::Result<()> {
    let mut config = Config::load(path)?;
    let url = config.database.read_url()?;
    if let Some(identity) = &config.identity {
        identity_secrets(identity)?;
    }
    if let Some(admin) = &config.emergency_admin {
        SecretString::from_file(&admin.password_file).context("emergency_admin.password_file")?;
    }
    if let Some(extensions) = &config.extensions {
        SigningKeys::load(&extensions.signing_keys).context("extensions.signing_keys")?;
        InstallationSecrets::load(&extensions.secret_file).context("extensions.secret_file")?;
    }
    let pool = PgPoolOptions::new().connect_lazy(&url)?;
    let key_file = config.secret_store_key(path);
    let secrets: Option<Arc<dyn SecretSource>> = if key_file.exists() {
        let key = SealingKey::load(&key_file).context("secret_store.key_file")?;
        Some(Arc::new(SealedSecrets::with_key(pool.clone(), key)))
    } else {
        None
    };
    let onedrive = OneDriveLink { app: None, secrets };
    if let Some(langfuse) = &config.telemetry.langfuse {
        SecretString::from_file(&langfuse.secret_key_file)
            .context("telemetry.langfuse.secret_key_file")?;
    }
    registry(&mut config, &pool, onedrive, Arc::new(NoTraces))?;
    Ok(())
}

fn identity_secrets(identity: &IdentityConfig) -> anyhow::Result<()> {
    match identity {
        IdentityConfig::Oidc(oidc) => {
            oidc.client_secret_file
                .read()
                .context("identity.client_secret_file")?;
        }
        IdentityConfig::Local(local) => {
            for account in &local.accounts {
                SecretString::from_file(&account.password_file).context("identity.accounts")?;
            }
        }
    }
    Ok(())
}
