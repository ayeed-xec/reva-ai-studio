use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use studio_compute::finetune::{
    FinetuneSettings, FinetuneSpace, HomeClaim, JOB_PREFIX, NAMESPACE, POD_PREFIX, SETTINGS_MAP,
    SessionPod, TEMPLATE_KEY, TEMPLATE_MAP,
};
use studio_compute::provider::ComputeError;
use studio_compute::workload::WorkloadPhase;

use super::client::{ClusterClient, ClusterError, ObjectRef, Removal};
use super::kind::Kind;
use super::manifest::JOB_NAME;
use super::objects::Job;
use super::readback::job_phase;

const FINISHED: [&str; 2] = ["Succeeded", "Failed"];
const READ_WRITE_ONCE: &str = "ReadWriteOnce";
const JOB_ENDED: [&str; 2] = ["Complete", "Failed"];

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
    #[serde(default)]
    labels: std::collections::BTreeMap<String, String>,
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

#[derive(Debug, Deserialize)]
struct JobItem {
    metadata: Meta,
    #[serde(default)]
    spec: JobItemSpec,
    #[serde(default)]
    status: JobItemStatus,
}

#[derive(Debug, Default, Deserialize)]
struct JobItemSpec {
    #[serde(default)]
    template: JobItemTemplate,
}

#[derive(Debug, Default, Deserialize)]
struct JobItemTemplate {
    #[serde(default)]
    spec: PodSpec,
}

#[derive(Debug, Default, Deserialize)]
struct JobItemStatus {
    #[serde(default)]
    conditions: Vec<JobCondition>,
}

#[derive(Debug, Deserialize)]
struct JobCondition {
    #[serde(rename = "type")]
    kind: String,
    status: String,
}

impl JobItem {
    fn finished(&self) -> bool {
        self.status.conditions.iter().any(|condition| {
            condition.status == "True" && JOB_ENDED.contains(&condition.kind.as_str())
        })
    }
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
        let jobs: Vec<JobItem> = self
            .cluster
            .list(Kind::JOBS, Some(NAMESPACE), &[])
            .await
            .map_err(compute_error)?;
        let job_names: Vec<String> = jobs.iter().map(|job| job.metadata.name.clone()).collect();
        let pods = pods
            .into_iter()
            .filter(|pod| {
                pod.metadata.name.starts_with(POD_PREFIX)
                    && pod
                        .metadata
                        .labels
                        .get(JOB_NAME)
                        .is_none_or(|job| !job_names.contains(job))
            })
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
            });
        let jobs = jobs
            .into_iter()
            .filter(|job| job.metadata.name.starts_with(JOB_PREFIX))
            .map(|job| SessionPod {
                stopping: job.metadata.deletion_timestamp.is_some(),
                finished: job.finished(),
                claims: job
                    .spec
                    .template
                    .spec
                    .volumes
                    .into_iter()
                    .filter_map(|volume| volume.persistent_volume_claim)
                    .map(|claim| claim.claim_name)
                    .collect(),
                name: job.metadata.name,
            });
        Ok(pods.chain(jobs).collect())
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

    async fn start_job(&self, name: &str, manifest: &str) -> Result<(), ComputeError> {
        self.cluster
            .apply_yaml(Self::object(Kind::JOBS, name), manifest)
            .await
            .map(|_| ())
            .map_err(compute_error)
    }

    async fn job(&self, name: &str) -> Result<Option<WorkloadPhase>, ComputeError> {
        Ok(self
            .get::<Job>(Kind::JOBS, name)
            .await?
            .map(|job| job_phase(&job)))
    }

    async fn stop_job(&self, name: &str, grace: Duration) -> Result<(), ComputeError> {
        let removal = Removal {
            grace_period_seconds: Some(u32::try_from(grace.as_secs()).unwrap_or(u32::MAX)),
            ..Removal::default()
        };
        self.cluster
            .delete(Self::object(Kind::JOBS, name), &Removal::default())
            .await
            .map_err(compute_error)?;
        for pod in self.job_pods(name).await? {
            self.cluster
                .delete(Self::object(Kind::PODS, &pod.metadata.name), &removal)
                .await
                .map_err(compute_error)?;
        }
        Ok(())
    }

    async fn job_log(&self, name: &str, tail_lines: u32) -> Result<Option<String>, ComputeError> {
        let Some(pod) = self.job_pods(name).await?.pop() else {
            return Ok(None);
        };
        self.cluster
            .logs(NAMESPACE, &pod.metadata.name, None, tail_lines)
            .await
            .map_err(compute_error)
    }
}

impl KubernetesFinetune {
    async fn job_pods(&self, job: &str) -> Result<Vec<PodItem>, ComputeError> {
        let selector = format!("{JOB_NAME}={job}");
        self.cluster
            .list(Kind::PODS, Some(NAMESPACE), &[("labelSelector", &selector)])
            .await
            .map_err(compute_error)
    }

    fn object(kind: Kind, name: &str) -> ObjectRef<'_> {
        ObjectRef {
            kind,
            namespace: Some(NAMESPACE),
            name,
        }
    }
}

fn compute_error(error: ClusterError) -> ComputeError {
    match error {
        ClusterError::Unauthenticated => ComputeError::Unauthenticated,
        ClusterError::Unavailable { .. } => ComputeError::Unavailable(error.to_string()),
        other => ComputeError::Rejected(other.to_string()),
    }
}
