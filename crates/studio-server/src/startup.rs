use std::path::Path;

use anyhow::Context;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use studio_auth::config::IdentityConfig;
use studio_auth::secret::SecretString;
use studio_extensions::{InstallationSecrets, SigningKeys};

use crate::adapters::{self, Ports};
use crate::config::Config;
use crate::registry::{self, Registry};

pub fn registry(config: &mut Config, pool: &PgPool) -> anyhow::Result<Registry> {
    let ports = Ports::from_config(
        &config.inference,
        &config.metrics,
        &config.blobs,
        &config.notifications,
        pool,
    )?;
    let optional = adapters::optional_plugins(config, &ports, pool)?;
    let gpus = adapters::gpu_devices(&config.monitoring.gpus)?;
    let mut available = registry::compiled_in(&ports, gpus)?;
    available.extend(optional);
    Ok(Registry::enabled(available, &config.plugins.enabled)?)
}

pub fn check_config(path: &Path) -> anyhow::Result<()> {
    let mut config = Config::load(path)?;
    let url = config.database.read_url()?;
    identity_secrets(&config.identity)?;
    if let Some(extensions) = &config.extensions {
        SigningKeys::load(&extensions.signing_keys).context("extensions.signing_keys")?;
        InstallationSecrets::load(&extensions.secret_file).context("extensions.secret_file")?;
    }
    let pool = PgPoolOptions::new().connect_lazy(&url)?;
    registry(&mut config, &pool)?;
    Ok(())
}

fn identity_secrets(identity: &IdentityConfig) -> anyhow::Result<()> {
    match identity {
        IdentityConfig::Oidc(oidc) => {
            SecretString::from_file(&oidc.client_secret_file)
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
