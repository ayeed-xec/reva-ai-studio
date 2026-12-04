use std::collections::BTreeMap;
use std::path::PathBuf;

use studio_auth::config::IdentityConfig;
use studio_auth::secret::Credential;

use super::connections::Connection;
use super::sign_in::{SignInMode, SignInSettings};
use crate::config::{ComputeConfig, Config, InferenceConfig, MetricsConfig};

const DEFAULT_RANCHER_CLUSTER: &str = "local";

#[derive(Debug, Default)]
pub struct FromFile {
    pub sign_in: Option<SignInSettings>,
    pub connections: BTreeMap<Connection, FileConnection>,
    pub rancher_cluster: String,
    pub langfuse: bool,
}

#[derive(Debug)]
pub struct FileConnection {
    pub address: String,
    pub token_file: Option<PathBuf>,
}

fn token_file(credential: &Credential) -> Option<PathBuf> {
    match credential {
        Credential::File(path) => Some(path.clone()),
        Credential::Stored(_) => None,
    }
}

impl FromFile {
    pub fn of(config: &Config) -> Self {
        let mut connections = BTreeMap::new();
        if let Some(ComputeConfig::Kubernetes(compute)) = &config.compute {
            connections.insert(
                Connection::Cluster,
                FileConnection {
                    address: compute.base_url.to_string(),
                    token_file: token_file(&compute.token_file),
                },
            );
        } else if let Some(console) = &config.clusterops {
            connections.insert(
                Connection::Cluster,
                FileConnection {
                    address: console.rancher_url.to_string(),
                    token_file: token_file(&console.token_file),
                },
            );
        }
        if let Some(InferenceConfig::VllmRouter {
            endpoint,
            token_file: token,
            researcher,
            ..
        }) = &config.inference
        {
            connections.insert(
                Connection::StudentRouter,
                FileConnection {
                    address: endpoint.to_string(),
                    token_file: token_file(token),
                },
            );
            if let Some(section) = researcher {
                connections.insert(
                    Connection::ResearcherRouter,
                    FileConnection {
                        address: section.endpoint.to_string(),
                        token_file: token_file(&section.token_file),
                    },
                );
            }
        }
        if let Some(MetricsConfig::Prometheus {
            endpoint,
            token_file: token,
        }) = &config.metrics
        {
            connections.insert(
                Connection::Prometheus,
                FileConnection {
                    address: endpoint.to_string(),
                    token_file: token_file(token),
                },
            );
        }
        if let Some(console) = &config.clusterops {
            connections.insert(
                Connection::Alertmanager,
                FileConnection {
                    address: console.alertmanager.address(),
                    token_file: None,
                },
            );
        }
        Self {
            sign_in: config.identity.as_ref().map(sign_in),
            connections,
            langfuse: config.telemetry.langfuse.is_some(),
            rancher_cluster: config.clusterops.as_ref().map_or_else(
                || DEFAULT_RANCHER_CLUSTER.to_owned(),
                |console| console.rancher_cluster.clone(),
            ),
        }
    }
}

fn sign_in(identity: &IdentityConfig) -> SignInSettings {
    match identity {
        IdentityConfig::Oidc(oidc) => SignInSettings {
            mode: SignInMode::Entra,
            issuer: Some(oidc.issuer.as_str().to_owned()),
            client_id: Some(oidc.client_id.clone()),
            access_contact: Some(oidc.access_contact.clone()),
        },
        IdentityConfig::Local(_) => SignInSettings {
            mode: SignInMode::Local,
            issuer: None,
            client_id: None,
            access_contact: None,
        },
    }
}
