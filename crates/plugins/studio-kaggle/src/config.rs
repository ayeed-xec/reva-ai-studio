use std::num::NonZeroU32;

use serde::Deserialize;
use url::Url;

const API_URL: &str = "https://www.kaggle.com/api/v1/";
const SITE_URL: &str = "https://www.kaggle.com/";
const MIB: u64 = 1_024 * 1_024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KaggleConfig {
    #[serde(default)]
    pub api_url: Option<Url>,
    #[serde(default)]
    pub site_url: Option<Url>,
    #[serde(default = "output_mib")]
    pub max_output_mib: NonZeroU32,
}

fn output_mib() -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(1_023)
}

impl Default for KaggleConfig {
    fn default() -> Self {
        Self {
            api_url: None,
            site_url: None,
            max_output_mib: output_mib(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub(crate) api: Url,
    pub(crate) site: Url,
    pub(crate) max_output_bytes: u64,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("kaggle.{0} must be an http or https address, such as {1}")]
    Address(&'static str, &'static str),
}

fn folder(
    url: Option<Url>,
    default: &'static str,
    key: &'static str,
) -> Result<Url, SettingsError> {
    let mut url = match url {
        Some(url) => url,
        None => Url::parse(default).map_err(|_| SettingsError::Address(key, default))?,
    };
    if !matches!(url.scheme(), "http" | "https") || url.cannot_be_a_base() {
        return Err(SettingsError::Address(key, default));
    }
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Ok(url)
}

impl TryFrom<KaggleConfig> for Settings {
    type Error = SettingsError;

    fn try_from(config: KaggleConfig) -> Result<Self, Self::Error> {
        Ok(Self {
            api: folder(config.api_url, API_URL, "api_url")?,
            site: folder(config.site_url, SITE_URL, "site_url")?,
            max_output_bytes: u64::from(config.max_output_mib.get()) * MIB,
        })
    }
}
