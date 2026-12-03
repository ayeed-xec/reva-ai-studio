use std::collections::BTreeMap;

use studio_auth::secret::{Credential, SecretString};
use studio_cluster::kubernetes::ServiceRef;
use url::Url;

use super::connections::{Connection, SavedConnection};
use crate::config::{ComputeConfig, Config, InferenceConfig, MetricsConfig};

pub fn overlay(config: &mut Config, saved: BTreeMap<Connection, SavedConnection>) {
    for (connection, saved) in saved {
        let applied = match connection {
            Connection::Cluster => cluster(config, &saved),
            Connection::StudentRouter => router(config, saved),
            Connection::Prometheus => prometheus(config, saved),
            Connection::Alertmanager => alertmanager(config, &saved),
        };
        if !applied {
            tracing::warn!(
                ?connection,
                "a connection saved in the studio could not be used; check it in Administration, Connections"
            );
        }
    }
}

fn copy(token: Option<&SecretString>) -> Option<Credential> {
    token.map(|token| Credential::Stored(SecretString::new(token.expose())))
}

fn cluster(config: &mut Config, saved: &SavedConnection) -> bool {
    let Ok(rancher) = Url::parse(&saved.address) else {
        return false;
    };
    if let Some(ComputeConfig::Kubernetes(compute)) = &mut config.compute {
        compute.base_url = rancher.clone();
        if let Some(token) = copy(saved.token.as_ref()) {
            compute.token_file = token;
        }
    }
    if let Some(console) = &mut config.clusterops {
        let api = format!(
            "{}/k8s/clusters/{}",
            saved.address.trim_end_matches('/'),
            console.rancher_cluster
        );
        let Ok(api) = Url::parse(&api) else {
            return false;
        };
        console.api_url = api;
        console.rancher_url = rancher;
        if let Some(token) = copy(saved.token.as_ref()) {
            console.token_file = token;
        }
    }
    true
}

fn router(config: &mut Config, saved: SavedConnection) -> bool {
    let Ok(address) = Url::parse(&saved.address) else {
        return false;
    };
    match (&mut config.inference, saved.token) {
        (
            Some(InferenceConfig::VllmRouter {
                endpoint,
                token_file,
                ..
            }),
            token,
        ) => {
            *endpoint = address;
            if let Some(token) = token {
                *token_file = Credential::Stored(token);
            }
            true
        }
        (_, Some(token)) => {
            config.inference = Some(InferenceConfig::VllmRouter {
                endpoint: address,
                token_file: Credential::Stored(token),
                default_model: None,
                embedding_models: Vec::new(),
            });
            true
        }
        (_, None) => false,
    }
}

fn prometheus(config: &mut Config, saved: SavedConnection) -> bool {
    let Ok(address) = Url::parse(&saved.address) else {
        return false;
    };
    match (&mut config.metrics, saved.token) {
        (
            Some(MetricsConfig::Prometheus {
                endpoint,
                token_file,
            }),
            token,
        ) => {
            *endpoint = address;
            if let Some(token) = token {
                *token_file = Credential::Stored(token);
            }
            true
        }
        (_, Some(token)) => {
            config.metrics = Some(MetricsConfig::Prometheus {
                endpoint: address,
                token_file: Credential::Stored(token),
            });
            true
        }
        (_, None) => false,
    }
}

fn alertmanager(config: &mut Config, saved: &SavedConnection) -> bool {
    let Ok(service) = saved.address.parse::<ServiceRef>() else {
        return false;
    };
    if let Some(console) = &mut config.clusterops {
        console.alertmanager = service;
    }
    true
}
