use std::fmt;
use std::str::FromStr;

use serde::Deserialize;

use super::client::ClusterError;
use super::kind::segment;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct ServiceRef {
    namespace: String,
    name: String,
    port: u16,
}

impl ServiceRef {
    pub(super) fn proxy_path(&self) -> String {
        format!(
            "api/v1/namespaces/{}/services/http:{}:{}/proxy",
            self.namespace, self.name, self.port
        )
    }

    pub fn address(&self) -> String {
        format!("{}/{}:{}", self.namespace, self.name, self.port)
    }

    pub fn proxy_url(&self, root: &str) -> String {
        format!("{root}/{}/", self.proxy_path())
    }
}

impl FromStr for ServiceRef {
    type Err = ClusterError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || {
            ClusterError::Invalid(format!(
                "`{text}` does not name a service; write it as namespace/service:port"
            ))
        };
        let (namespace, rest) = text.split_once('/').ok_or_else(invalid)?;
        let (name, port) = rest.split_once(':').ok_or_else(invalid)?;
        Ok(Self {
            namespace: segment(namespace)?.to_owned(),
            name: segment(name)?.to_owned(),
            port: port.parse().map_err(|_| invalid())?,
        })
    }
}

impl TryFrom<String> for ServiceRef {
    type Error = ClusterError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl fmt::Display for ServiceRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "service `{}/{}`", self.namespace, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_namespace_name_and_port_into_a_proxy_path() -> Result<(), ClusterError> {
        let service: ServiceRef = "cattle-monitoring-system/alertmanager-main:9093".parse()?;

        assert_eq!(
            service.proxy_path(),
            "api/v1/namespaces/cattle-monitoring-system/services/http:alertmanager-main:9093/proxy"
        );
        Ok(())
    }

    #[test]
    fn refuses_text_without_a_namespace_or_port() {
        for text in [
            "alertmanager:9093",
            "monitoring/alertmanager",
            "a/b:port",
            "a/../b:1",
        ] {
            assert!(text.parse::<ServiceRef>().is_err(), "{text}");
        }
    }
}
