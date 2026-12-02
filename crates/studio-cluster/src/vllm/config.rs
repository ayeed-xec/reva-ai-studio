use std::net::IpAddr;
use std::time::Duration;

use studio_ports::inference::{ModelId, Tier};
use studio_ports::value::SecretText;
use url::Url;

#[derive(Debug, Clone)]
pub struct RouterConfig {
    pub student: TierRoute,
    pub researcher: TierRoute,
    pub timeouts: RouterTimeouts,
}

#[derive(Debug, Clone)]
pub struct TierRoute {
    pub base_url: Url,
    pub key: SecretText,
    pub embedding_models: Vec<ModelId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouterTimeouts {
    pub connect: Duration,
    pub answer: Duration,
    pub idle: Duration,
}

impl Default for RouterTimeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(3),
            answer: Duration::from_secs(30),
            idle: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RouterSetupError {
    #[error(
        "the {tier} router URL `{url}` must use https, since the router key travels with every request"
    )]
    NotHttps { tier: &'static str, url: Url },
    #[error("the {tier} router URL `{url}` cannot be a base for API paths: {source}")]
    NotABase {
        tier: &'static str,
        url: Url,
        source: url::ParseError,
    },
    #[error("the HTTP client for the inference routers could not be built: {0}")]
    Client(#[from] reqwest::Error),
}

pub(super) fn tier_name(tier: Tier) -> &'static str {
    match tier {
        Tier::Student => "student",
        Tier::Researcher => "researcher",
    }
}

pub(super) fn api_base(tier: Tier, url: &Url) -> Result<Url, RouterSetupError> {
    let encrypted = url.scheme() == "https";
    let local = url.scheme() == "http" && url.host_str().is_some_and(is_loopback);
    if !(encrypted || local) {
        return Err(RouterSetupError::NotHttps {
            tier: tier_name(tier),
            url: url.clone(),
        });
    }
    let mut base = url.clone();
    if !base.path().ends_with('/') {
        let path = format!("{}/", base.path());
        base.set_path(&path);
    }
    Ok(base)
}

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn base(value: &str) -> Result<Url, Box<dyn std::error::Error>> {
        Ok(api_base(Tier::Student, &Url::parse(value)?)?)
    }

    #[test]
    fn keeps_the_tier_path_when_api_paths_are_joined() -> TestResult {
        let base = base("https://router.example.org/student/v1")?;

        assert_eq!(
            base.join("chat/completions")?.as_str(),
            "https://router.example.org/student/v1/chat/completions"
        );
        Ok(())
    }

    #[test]
    fn refuses_plain_http_to_a_remote_router() -> TestResult {
        let refused = api_base(
            Tier::Researcher,
            &Url::parse("http://router.example.org/researcher/v1")?,
        );

        assert!(matches!(
            refused,
            Err(RouterSetupError::NotHttps {
                tier: "researcher",
                ..
            })
        ));
        Ok(())
    }

    #[test]
    fn accepts_plain_http_on_the_loopback_interface() -> TestResult {
        base("http://localhost:8000/student/v1")?;
        Ok(())
    }
}
