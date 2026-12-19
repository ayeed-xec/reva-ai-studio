use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use studio_compute::cards::{CardOps, LayoutRun};
use studio_compute::provider::ComputeError;
use studio_ports::gpu::NodeName;
use time::OffsetDateTime;

use super::client::{ClusterClient, ClusterError, ObjectRef, Removal};
use super::kind::Kind;

pub const ENGINE_NAMESPACE: &str = "reva-inference";
pub const EXPORTER_NAMESPACE: &str = "gpu-monitoring";
pub const EXPORTER_SELECTOR: &str = "app=nvidia-dcgm-exporter";
pub const LAYOUT_NAMESPACE: &str = "reva-gpu-admin";
pub const LAYOUT_FILE: &str = "/etc/reva/mig-layout";
pub const LAYOUT_UNIT: &str = "reva-mig-layout.service";
const NODE_LABEL: &str = "studio.reva.edu.in/mig-node";
const MANAGED: &str = "app.kubernetes.io/managed-by";
const KEEP_FINISHED_SECONDS: u32 = 86_400;

pub struct KubernetesCards {
    cluster: ClusterClient,
    image: String,
}

#[derive(Debug, Default, Deserialize)]
struct Meta {
    name: String,
    #[serde(
        rename = "creationTimestamp",
        default,
        with = "time::serde::rfc3339::option"
    )]
    created: Option<OffsetDateTime>,
}

#[derive(Debug, Default, Deserialize)]
struct Named {
    #[serde(default)]
    metadata: Meta,
}

#[derive(Debug, Default, Deserialize)]
struct JobStatus {
    #[serde(default)]
    succeeded: u32,
    #[serde(default)]
    failed: u32,
}

#[derive(Debug, Default, Deserialize)]
struct LayoutJob {
    #[serde(default)]
    metadata: Meta,
    #[serde(default)]
    status: JobStatus,
}

impl KubernetesCards {
    pub fn new(cluster: ClusterClient, image: impl Into<String>) -> Self {
        Self {
            cluster,
            image: image.into(),
        }
    }

    async fn layout_jobs(&self, node: &NodeName) -> Result<Vec<LayoutJob>, ComputeError> {
        let selector = format!("{NODE_LABEL}={}", node.as_str());
        let mut jobs: Vec<LayoutJob> = self
            .cluster
            .list(
                Kind::JOBS,
                Some(LAYOUT_NAMESPACE),
                &[("labelSelector", &selector)],
            )
            .await
            .map_err(compute_error)?;
        jobs.sort_by_key(|job| job.metadata.created);
        Ok(jobs)
    }

    async fn remove(&self, kind: Kind, namespace: &str, name: &str) -> Result<(), ComputeError> {
        self.cluster
            .delete(
                ObjectRef {
                    kind,
                    namespace: Some(namespace),
                    name,
                },
                &Removal::default(),
            )
            .await
            .map(drop)
            .map_err(compute_error)
    }
}

pub fn layout_job(node: &NodeName, layout: &str, image: &str, name: &str) -> Value {
    let script =
        format!("printf '%s' \"$LAYOUT\" > {LAYOUT_FILE} && systemctl restart {LAYOUT_UNIT}");
    json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": {
            "name": name,
            "namespace": LAYOUT_NAMESPACE,
            "labels": { NODE_LABEL: node.as_str(), MANAGED: "reva-ai-studio" },
        },
        "spec": {
            "backoffLimit": 0,
            "ttlSecondsAfterFinished": KEEP_FINISHED_SECONDS,
            "template": {
                "metadata": { "labels": { NODE_LABEL: node.as_str() } },
                "spec": {
                    "nodeName": node.as_str(),
                    "hostPID": true,
                    "restartPolicy": "Never",
                    "automountServiceAccountToken": false,
                    "tolerations": [{ "operator": "Exists" }],
                    "containers": [{
                        "name": "mig-layout",
                        "image": image,
                        "env": [{ "name": "LAYOUT", "value": layout }],
                        "command": [
                            "nsenter", "-t", "1", "-m", "-u", "-i", "-n", "-p", "--",
                            "sh", "-c", script,
                        ],
                        "securityContext": { "privileged": true, "runAsUser": 0, "runAsNonRoot": false },
                    }],
                },
            },
        },
    })
}

pub fn engine_pod(engine: &str, pod: &str) -> bool {
    pod.strip_prefix(engine)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|rest| rest.split('-').count() == 2)
}

#[async_trait]
impl CardOps for KubernetesCards {
    async fn scale_engine(&self, engine: &str, replicas: u32) -> Result<(), ComputeError> {
        self.cluster
            .patch(
                ObjectRef {
                    kind: Kind::VLLM_RUNTIMES,
                    namespace: Some(ENGINE_NAMESPACE),
                    name: engine,
                },
                &json!({ "spec": { "deploymentConfig": { "replicas": replicas } } }),
            )
            .await
            .map(drop)
            .map_err(compute_error)
    }

    async fn engine_pods(&self, engine: &str) -> Result<u32, ComputeError> {
        let pods: Vec<Named> = self
            .cluster
            .list(Kind::PODS, Some(ENGINE_NAMESPACE), &[])
            .await
            .map_err(compute_error)?;
        let count = pods
            .iter()
            .filter(|pod| engine_pod(engine, &pod.metadata.name))
            .count();
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }

    async fn write_layout(&self, node: &NodeName, layout: &str) -> Result<(), ComputeError> {
        for old in self.layout_jobs(node).await? {
            self.remove(Kind::JOBS, LAYOUT_NAMESPACE, &old.metadata.name)
                .await?;
        }
        let name = format!(
            "mig-layout-{}-{}",
            node.as_str(),
            OffsetDateTime::now_utc().unix_timestamp()
        );
        self.cluster
            .create(
                Kind::JOBS,
                Some(LAYOUT_NAMESPACE),
                &layout_job(node, layout, &self.image, &name),
            )
            .await
            .map(drop)
            .map_err(compute_error)
    }

    async fn layout_run(&self, node: &NodeName) -> Result<Option<LayoutRun>, ComputeError> {
        Ok(self.layout_jobs(node).await?.last().map(|job| {
            if job.status.succeeded > 0 {
                LayoutRun::Succeeded
            } else if job.status.failed > 0 {
                LayoutRun::Failed
            } else {
                LayoutRun::Running
            }
        }))
    }

    async fn restart_exporter(&self, node: &NodeName) -> Result<(), ComputeError> {
        let on_node = format!("spec.nodeName={}", node.as_str());
        let pods: Vec<Named> = self
            .cluster
            .list(
                Kind::PODS,
                Some(EXPORTER_NAMESPACE),
                &[
                    ("labelSelector", EXPORTER_SELECTOR),
                    ("fieldSelector", &on_node),
                ],
            )
            .await
            .map_err(compute_error)?;
        for pod in pods {
            self.remove(Kind::PODS, EXPORTER_NAMESPACE, &pod.metadata.name)
                .await?;
        }
        Ok(())
    }
}

fn compute_error(error: ClusterError) -> ComputeError {
    match error {
        ClusterError::Unauthenticated => ComputeError::Unauthenticated,
        ClusterError::Unavailable { .. } => ComputeError::Unavailable(error.to_string()),
        other => ComputeError::Rejected(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_the_named_engines_pods() {
        assert!(engine_pod("student-llm", "student-llm-7d9f8-abcde"));
        assert!(!engine_pod("student-llm", "student-llm2-7d9f8-abcde"));
        assert!(!engine_pod("student-llm", "student-llm-router-7d9f8-abcde"));
    }

    #[test]
    fn the_layout_job_is_pinned_privileged_and_restarts_the_unit()
    -> Result<(), studio_ports::value::InvalidValue> {
        let node = NodeName::new("worker-1")?;
        let job = layout_job(
            &node,
            "0 4g.96gb\n1 2g.48gb,2g.48gb\n",
            "busybox",
            "mig-layout-worker-1-1",
        );

        let pod = &job["spec"]["template"]["spec"];
        assert_eq!(pod["nodeName"], "worker-1");
        assert_eq!(pod["hostPID"], true);
        assert_eq!(pod["containers"][0]["securityContext"]["privileged"], true);
        assert_eq!(pod["containers"][0]["securityContext"]["runAsUser"], 0);
        assert_eq!(
            pod["containers"][0]["env"][0]["value"],
            "0 4g.96gb\n1 2g.48gb,2g.48gb\n"
        );
        assert!(
            pod["containers"][0]["command"][11]
                .as_str()
                .is_some_and(|script| script.contains("systemctl restart reva-mig-layout.service"))
        );
        Ok(())
    }
}
