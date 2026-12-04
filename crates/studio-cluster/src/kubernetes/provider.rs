use std::collections::BTreeSet;
use std::time::Duration;

use async_trait::async_trait;
use serde::Serialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use studio_compute::labels::Labels;
use studio_compute::names::{Namespace, ResourceName, WorkloadName};
use studio_compute::node::{GpuReading, UnreadNamespace};
use studio_compute::provider::{ComputeError, ComputeProvider};
use studio_compute::workload::{Workload, WorkloadKind, WorkloadSpec};

use super::api::{Action, ApiClient, Reply, Resource, Scope};
use super::manifest;
use super::namespaces::{Admitted, AllowedNamespaces};
use super::nodes;
use super::objects::{DeleteOptions, Job, List, Node, ObjectMeta, Pod, Preconditions};
use super::readback::{self, Reader};

const ACTIVE_PODS: &str = "status.phase!=Succeeded,status.phase!=Failed";
const ORPHAN: &str = "Orphan";

pub struct KubernetesProvider {
    api: ApiClient,
    namespaces: AllowedNamespaces,
    gpu_namespaces: BTreeSet<Namespace>,
    gpu_resources: BTreeSet<ResourceName>,
}

enum Found {
    Session(Pod),
    BatchJob(Job),
}

impl KubernetesProvider {
    pub(super) fn new(
        api: ApiClient,
        namespaces: AllowedNamespaces,
        gpu_namespaces: BTreeSet<Namespace>,
        gpu_resources: BTreeSet<ResourceName>,
    ) -> Self {
        Self {
            api,
            namespaces,
            gpu_namespaces,
            gpu_resources,
        }
    }

    fn reader<'a>(&'a self, namespace: Admitted<'a>) -> Reader<'a> {
        Reader {
            namespace: namespace.namespace(),
            gpu_resources: &self.gpu_resources,
        }
    }

    async fn find(
        &self,
        namespace: Admitted<'_>,
        name: &WorkloadName,
    ) -> Result<Option<Found>, ComputeError> {
        let pod = Action::get(Resource::Pods, namespace, name.as_str());
        let session = self
            .api
            .fetch::<Pod>(&pod, &[])
            .await?
            .found()
            .filter(|pod| readback::is_session(&pod.metadata));
        if let Some(pod) = session {
            return Ok(Some(Found::Session(pod)));
        }
        let job = Action::get(Resource::Jobs, namespace, name.as_str());
        Ok(self
            .api
            .fetch::<Job>(&job, &[])
            .await?
            .found()
            .filter(|job| readback::is_managed(&job.metadata))
            .map(Found::BatchJob))
    }

    async fn list<T: DeserializeOwned>(
        &self,
        resource: Resource,
        namespace: Admitted<'_>,
        selector: &str,
    ) -> Result<Vec<T>, ComputeError> {
        let action = Action::list(resource, Scope::Namespace(namespace));
        let list: List<T> = self
            .api
            .listed(&action, &[("labelSelector", selector)])
            .await?;
        Ok(list.items)
    }

    async fn job_pods(&self, namespace: Admitted<'_>, job: &str) -> Result<Vec<Pod>, ComputeError> {
        self.list(Resource::Pods, namespace, &manifest::job_pods_selector(job))
            .await
    }

    async fn create<T: Serialize + DeserializeOwned>(
        &self,
        resource: Resource,
        namespace: Admitted<'_>,
        spec: &WorkloadSpec,
        object: &T,
    ) -> Result<T, ComputeError> {
        match self
            .api
            .submit(&Action::create(resource, namespace), object)
            .await?
        {
            Reply::Body(created) => Ok(created),
            Reply::Conflict => Err(already_exists(spec)),
            Reply::Missing => Err(ComputeError::Rejected(format!(
                "namespace `{}` does not exist on the cluster",
                spec.namespace
            ))),
        }
    }

    async fn remove(
        &self,
        resource: Resource,
        namespace: Admitted<'_>,
        metadata: &ObjectMeta,
        grace: Option<Duration>,
        propagation: Option<&'static str>,
    ) -> Result<(), ComputeError> {
        let options = DeleteOptions {
            api_version: "v1",
            kind: "DeleteOptions",
            grace_period_seconds: grace.map(|grace| grace.as_secs()),
            propagation_policy: propagation,
            preconditions: Preconditions {
                uid: metadata.uid.clone(),
            },
        };
        let action = Action::delete(resource, namespace, &metadata.name);
        self.api
            .submit::<_, IgnoredAny>(&action, &options)
            .await
            .map(drop)
    }
}

#[async_trait]
impl ComputeProvider for KubernetesProvider {
    async fn gpu_nodes(&self, namespaces: &[Namespace]) -> Result<GpuReading, ComputeError> {
        let nodes: List<Node> = self
            .api
            .listed(&Action::list(Resource::Nodes, Scope::Cluster), &[])
            .await?;
        let watched: BTreeSet<&Namespace> = self
            .namespaces
            .iter()
            .chain(&self.gpu_namespaces)
            .chain(namespaces)
            .collect();
        let mut pods = Vec::new();
        let mut unread = Vec::new();
        for namespace in watched {
            let action = Action::list(Resource::Pods, Scope::Watched(namespace));
            match self
                .api
                .listed::<List<Pod>>(&action, &[("fieldSelector", ACTIVE_PODS)])
                .await
            {
                Ok(list) => pods.extend(list.items),
                Err(error @ ComputeError::Forbidden { .. }) => unread.push(UnreadNamespace {
                    namespace: namespace.clone(),
                    reason: error.to_string(),
                }),
                Err(error) => return Err(error),
            }
        }
        Ok(GpuReading {
            nodes: nodes::gpu_nodes(&nodes.items, &pods, &self.gpu_resources)?,
            unread,
        })
    }

    async fn create_workload(&self, spec: &WorkloadSpec) -> Result<Workload, ComputeError> {
        let namespace = self.namespaces.admit(&spec.namespace)?;
        if self.find(namespace, &spec.name).await?.is_some() {
            return Err(already_exists(spec));
        }
        let reader = self.reader(namespace);
        match spec.kind {
            WorkloadKind::Session => {
                let pod = manifest::pod(spec);
                let created = self.create(Resource::Pods, namespace, spec, &pod).await?;
                reader.session(&created)
            }
            WorkloadKind::BatchJob => {
                let job = manifest::job(spec);
                let created = self.create(Resource::Jobs, namespace, spec, &job).await?;
                reader.batch_job(&created, &[])
            }
        }
    }

    async fn workload(
        &self,
        namespace: &Namespace,
        name: &WorkloadName,
    ) -> Result<Option<Workload>, ComputeError> {
        let namespace = self.namespaces.admit(namespace)?;
        let reader = self.reader(namespace);
        match self.find(namespace, name).await? {
            None => Ok(None),
            Some(Found::Session(pod)) => reader.session(&pod).map(Some),
            Some(Found::BatchJob(job)) => {
                let pods = self.job_pods(namespace, &job.metadata.name).await?;
                reader.batch_job(&job, &pods).map(Some)
            }
        }
    }

    async fn delete_workload(
        &self,
        namespace: &Namespace,
        name: &WorkloadName,
        grace: Duration,
    ) -> Result<(), ComputeError> {
        let namespace = self.namespaces.admit(namespace)?;
        match self.find(namespace, name).await? {
            Some(Found::Session(pod)) => {
                self.remove(Resource::Pods, namespace, &pod.metadata, Some(grace), None)
                    .await
            }
            found => {
                if let Some(Found::BatchJob(job)) = found {
                    self.remove(Resource::Jobs, namespace, &job.metadata, None, Some(ORPHAN))
                        .await?;
                }
                for pod in self.job_pods(namespace, name.as_str()).await? {
                    self.remove(Resource::Pods, namespace, &pod.metadata, Some(grace), None)
                        .await?;
                }
                Ok(())
            }
        }
    }

    async fn list_workloads(
        &self,
        namespace: &Namespace,
        matching: &Labels,
    ) -> Result<Vec<Workload>, ComputeError> {
        let namespace = self.namespaces.admit(namespace)?;
        let selector = manifest::selector(matching);
        let pods: Vec<Pod> = self.list(Resource::Pods, namespace, &selector).await?;
        let jobs: Vec<Job> = self.list(Resource::Jobs, namespace, &selector).await?;
        let reader = self.reader(namespace);
        pods.iter()
            .filter(|pod| readback::is_session(&pod.metadata))
            .map(|pod| reader.session(pod))
            .chain(jobs.iter().map(|job| reader.batch_job(job, &pods)))
            .collect()
    }
}

fn already_exists(spec: &WorkloadSpec) -> ComputeError {
    ComputeError::AlreadyExists {
        namespace: spec.namespace.clone(),
        name: spec.name.clone(),
    }
}
