use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use studio_compute::finetune::{
    FinetuneSettings, FinetuneSpace, HomeClaim, NAMESPACE, POD_PREFIX, SETTINGS_MAP, SessionPod,
    TEMPLATE_KEY, TEMPLATE_MAP,
};
use studio_compute::provider::ComputeError;

use super::client::{ClusterClient, ClusterError, ObjectRef, Removal};
use super::kind::Kind;

const FINISHED: [&str; 2] = ["Succeeded", "Failed"];
const READ_WRITE_ONCE: &str = "ReadWriteOnce";

pub struct KubernetesFinetune {
    cluster: ClusterClient,
}

#[derive(Debug, Default, Deserialize)]
struct ConfigMap {
    #[serde(default)]
    data: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct PodItem {
    metadata: Meta,
    #[serde(default)]
    spec: PodSpec,
    #[serde(default)]
    status: PodStatus,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meta {
    name: String,
    deletion_timestamp: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct PodSpec {
    #[serde(default)]
    volumes: Vec<Volume>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Volume {
    persistent_volume_claim: Option<Claim>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Claim {
    claim_name: String,
}

#[derive(Debug, Default, Deserialize)]
struct PodStatus {
    phase: Option<String>,
}

impl KubernetesFinetune {
    pub fn new(cluster: ClusterClient) -> Self {
        Self { cluster }
    }

    async fn map(&self, name: &str) -> Result<ConfigMap, ComputeError> {
        Ok(self
            .get::<ConfigMap>(Kind::CONFIG_MAPS, name)
            .await?
            .unwrap_or_default())
    }

    async fn get<T: DeserializeOwned>(
        &self,
        kind: Kind,
        name: &str,
    ) -> Result<Option<T>, ComputeError> {
        self.cluster
            .get(ObjectRef {
                kind,
                namespace: Some(NAMESPACE),
                name,
            })
            .await
            .map_err(compute_error)
    }
}

#[async_trait]
impl FinetuneSpace for KubernetesFinetune {
    async fn settings(&self) -> Result<FinetuneSettings, ComputeError> {
        let values = self.map(SETTINGS_MAP).await?.data;
        let template = self.map(TEMPLATE_MAP).await?.data.remove(TEMPLATE_KEY);
        Ok(FinetuneSettings { values, template })
    }

    async fn session_pods(&self) -> Result<Vec<SessionPod>, ComputeError> {
        let pods: Vec<PodItem> = self
            .cluster
            .list(Kind::PODS, Some(NAMESPACE), &[])
            .await
            .map_err(compute_error)?;
        Ok(pods
            .into_iter()
            .filter(|pod| pod.metadata.name.starts_with(POD_PREFIX))
            .map(|pod| SessionPod {
                stopping: pod.metadata.deletion_timestamp.is_some(),
                finished: pod
                    .status
                    .phase
                    .as_deref()
                    .is_some_and(|phase| FINISHED.contains(&phase)),
                claims: pod
                    .spec
                    .volumes
                    .into_iter()
                    .filter_map(|volume| volume.persistent_volume_claim)
                    .map(|claim| claim.claim_name)
                    .collect(),
                name: pod.metadata.name,
            })
            .collect())
    }

    async fn has_claim(&self, name: &str) -> Result<bool, ComputeError> {
        Ok(self
            .get::<serde_json::Value>(Kind::PERSISTENT_VOLUME_CLAIMS, name)
            .await?
            .is_some())
    }

    async fn create_home(&self, home: &HomeClaim) -> Result<(), ComputeError> {
        let body = json!({
            "apiVersion": "v1",
            "kind": "PersistentVolumeClaim",
            "metadata": {
                "name": home.name,
                "namespace": NAMESPACE,
                "labels": { "app.kubernetes.io/managed-by": "reva-ai-studio" },
            },
            "spec": {
                "accessModes": [READ_WRITE_ONCE],
                "storageClassName": home.storage_class,
                "resources": { "requests": { "storage": home.size } },
            },
        });
        match self
            .cluster
            .create(Kind::PERSISTENT_VOLUME_CLAIMS, Some(NAMESPACE), &body)
            .await
        {
            Ok(_) | Err(ClusterError::Changed { .. }) => Ok(()),
            Err(error) => Err(compute_error(error)),
        }
    }

    async fn start_pod(&self, name: &str, manifest: &str) -> Result<(), ComputeError> {
        self.cluster
            .apply_yaml(
                ObjectRef {
                    kind: Kind::PODS,
                    namespace: Some(NAMESPACE),
                    name,
                },
                manifest,
            )
            .await
            .map(|_| ())
            .map_err(compute_error)
    }

    async fn stop_pod(&self, name: &str, grace: Duration) -> Result<(), ComputeError> {
        let removal = Removal {
            grace_period_seconds: Some(u32::try_from(grace.as_secs()).unwrap_or(u32::MAX)),
            ..Removal::default()
        };
        self.cluster
            .delete(
                ObjectRef {
                    kind: Kind::PODS,
                    namespace: Some(NAMESPACE),
                    name,
                },
                &removal,
            )
            .await
            .map(|_| ())
            .map_err(compute_error)
    }
}

fn compute_error(error: ClusterError) -> ComputeError {
    match error {
        ClusterError::Unauthenticated => ComputeError::Unauthenticated,
        ClusterError::Unavailable { .. } => ComputeError::Unavailable(error.to_string()),
        other => ComputeError::Rejected(other.to_string()),
    }
}
