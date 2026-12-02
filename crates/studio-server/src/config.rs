use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::Deserialize;

const DEFAULT_MAX_CONNECTIONS: NonZeroU32 = NonZeroU32::MIN.saturating_add(9);

#[derive(Debug, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    #[serde(default)]
    pub plugins: PluginsConfig,
}

#[derive(Debug, Deserialize)]
pub struct ServerConfig {
    pub listen: SocketAddr,
    pub metrics_listen: SocketAddr,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseConfig {
    pub url_file: PathBuf,
    #[serde(default = "default_max_connections")]
    pub max_connections: NonZeroU32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginsConfig {
    #[serde(default)]
    pub enabled: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not valid studio.toml: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{path} is empty; write the Postgres connection URL into it")]
    EmptyDatabaseUrl { path: PathBuf },
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = read(path)?;
        Self::parse(&text, path)
    }

    pub fn parse(text: &str, path: &Path) -> Result<Self, ConfigError> {
        toml::from_str(text).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        })
    }
}

impl DatabaseConfig {
    pub fn read_url(&self) -> Result<String, ConfigError> {
        let url = read(&self.url_file)?.trim().to_owned();
        if url.is_empty() {
            return Err(ConfigError::EmptyDatabaseUrl {
                path: self.url_file.clone(),
            });
        }
        Ok(url)
    }
}

fn read(path: &Path) -> Result<String, ConfigError> {
    std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: path.to_owned(),
        source,
    })
}

fn default_max_connections() -> NonZeroU32 {
    DEFAULT_MAX_CONNECTIONS
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Config, ConfigError};

    const MINIMAL: &str = r#"
        [server]
        listen = "127.0.0.1:8080"
        metrics_listen = "127.0.0.1:9464"

        [database]
        url_file = "/etc/reva-studio/database_url"
    "#;

    #[test]
    fn reads_the_minimal_configuration_with_defaults() -> Result<(), ConfigError> {
        let config = Config::parse(MINIMAL, Path::new("studio.toml"))?;

        assert_eq!(config.server.listen.port(), 8080);
        assert_eq!(config.database.max_connections.get(), 10);
        assert_eq!(config.plugins.enabled, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn keeps_sections_that_other_packages_own() -> Result<(), ConfigError> {
        let text = format!("{MINIMAL}\n[cluster]\nbase_url = \"https://gpu.reva.edu.in\"\n");

        let config = Config::parse(&text, Path::new("studio.toml"))?;

        assert_eq!(config.server.metrics_listen.port(), 9464);
        Ok(())
    }

    #[test]
    fn names_the_file_and_the_mistake_when_a_database_key_is_misspelt() {
        let text = MINIMAL.replace("url_file", "url_fiel");

        let error = Config::parse(&text, Path::new("/etc/reva-studio/studio.toml"))
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();

        assert!(error.starts_with("/etc/reva-studio/studio.toml is not valid studio.toml"));
        assert!(error.contains("url_fiel"));
    }
}
