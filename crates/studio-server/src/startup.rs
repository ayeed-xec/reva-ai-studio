use std::path::Path;

use anyhow::Context;
use studio_auth::config::IdentityConfig;
use studio_auth::secret::SecretString;

use crate::adapters::{self, Ports};
use crate::config::Config;
use crate::registry::{self, Registry};

pub fn registry(config: &Config) -> anyhow::Result<Registry> {
    let ports = Ports::from_config(
        &config.inference,
        &config.metrics,
        &config.blobs,
        &config.notifications,
    )?;
    let gpus = adapters::gpu_devices(&config.monitoring.gpus)?;
    Ok(Registry::enabled(
        registry::compiled_in(&ports, gpus)?,
        &config.plugins.enabled,
    )?)
}

pub fn check_config(path: &Path) -> anyhow::Result<()> {
    let config = Config::load(path)?;
    config.database.read_url()?;
    identity_secrets(&config.identity)?;
    registry(&config)?;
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
