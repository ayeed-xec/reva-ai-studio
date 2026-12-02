#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error(
        "{0} is not set; the host shows its value on the installation's page in the admin console"
    )]
    Missing(&'static str),
    #[error("PORT is `{0}`, which is not a port number from 1 to 65535")]
    InvalidPort(String),
}

pub struct Settings {
    pub host_url: String,
    pub extension_url: String,
    pub installation_token: String,
    pub webhook_secret: String,
    pub port: u16,
}

impl Settings {
    pub fn from_env() -> Result<Self, SettingsError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, SettingsError> {
        let required = |name: &'static str| {
            lookup(name)
                .filter(|value| !value.trim().is_empty())
                .ok_or(SettingsError::Missing(name))
        };
        let port = required("PORT")?;
        Ok(Self {
            host_url: required("STUDIO_HOST_URL")?,
            extension_url: required("STUDIO_EXTENSION_URL")?,
            installation_token: required("STUDIO_INSTALLATION_TOKEN")?,
            webhook_secret: required("STUDIO_WEBHOOK_SECRET")?,
            port: port
                .parse()
                .ok()
                .filter(|port| *port > 0)
                .ok_or(SettingsError::InvalidPort(port))?,
        })
    }
}
