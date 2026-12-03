use std::net::IpAddr;
use std::path::PathBuf;

use serde::Deserialize;
use url::Url;
use uuid::Uuid;

use crate::groups::GroupMap;
use crate::persona::Persona;
use crate::secret::Credential;

#[derive(Debug, Deserialize)]
#[serde(tag = "adapter", rename_all = "snake_case")]
pub enum IdentityConfig {
    Oidc(OidcConfig),
    Local(LocalConfig),
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalConfig {
    #[serde(default)]
    pub accounts: Vec<LocalAccountConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalAccountConfig {
    pub username: String,
    pub display_name: String,
    pub persona: Persona,
    pub password_file: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OidcConfig {
    pub issuer: IssuerUrl,
    pub client_id: String,
    pub client_secret_file: Credential,
    pub access_contact: String,
    #[serde(default)]
    pub groups: Option<GroupMap>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct IssuerUrl(String);

impl IssuerUrl {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn of_entra_tenant(tenant: &str) -> Result<Self, IssuerUrlError> {
        let tenant = Uuid::parse_str(tenant.trim()).map_err(|_| IssuerUrlError::NotATenant {
            value: tenant.to_owned(),
        })?;
        Self::try_from(format!(
            "https://login.microsoftonline.com/{}/v2.0",
            tenant.hyphenated()
        ))
    }

    pub(crate) fn discovery_url(&self) -> Result<Url, url::ParseError> {
        Url::parse(&format!(
            "{}/.well-known/openid-configuration",
            self.0.trim_end_matches('/')
        ))
    }
}

impl TryFrom<String> for IssuerUrl {
    type Error = IssuerUrlError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let url = Url::parse(&value).map_err(|source| IssuerUrlError::NotAUrl {
            value: value.clone(),
            source,
        })?;
        let encrypted = url.scheme() == "https";
        let local = url.scheme() == "http" && url.host_str().is_some_and(is_loopback);
        if encrypted || local {
            Ok(Self(value))
        } else {
            Err(IssuerUrlError::NotHttps { value })
        }
    }
}

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

#[derive(Debug, thiserror::Error)]
pub enum IssuerUrlError {
    #[error("the identity issuer `{value}` is not a URL: {source}")]
    NotAUrl {
        value: String,
        source: url::ParseError,
    },
    #[error("the identity issuer `{value}` must use https")]
    NotHttps { value: String },
    #[error(
        "the tenant ID `{value}` is not a directory (tenant) ID; copy it from the Overview page of the app registration"
    )]
    NotATenant { value: String },
}
