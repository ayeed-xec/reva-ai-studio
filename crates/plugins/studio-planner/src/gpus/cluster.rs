use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SERVICE_ACCOUNT: &str = "/var/run/secrets/kubernetes.io/serviceaccount";
pub const GPU_RESOURCE: &str = "nvidia.com/gpu";
pub const PRODUCT_LABEL: &str = "nvidia.com/gpu.product";
pub const MEMORY_LABEL: &str = "nvidia.com/gpu.memory";
pub const COUNT_LABEL: &str = "nvidia.com/gpu.count";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PAGE: &str = "500";
const MAX_PAGES: usize = 50;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GpuImportConfig {
    #[serde(default)]
    pub api_url: Option<String>,
    #[serde(default)]
    pub token_file: Option<PathBuf>,
    #[serde(default)]
    pub ca_file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClusterSource {
    InCluster {
        account: PathBuf,
        host: Option<String>,
        port: Option<String>,
    },
    Api {
        url: String,
        token_file: PathBuf,
        ca_file: Option<PathBuf>,
    },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigProblem {
    #[error(
        "gpu_import.api_url must start with https://, for example https://rancher.example.org/k8s/clusters/c-m-abcde"
    )]
    NotHttps,
    #[error("gpu_import.token_file is needed with gpu_import.api_url")]
    NoTokenFile,
    #[error("gpu_import.token_file and gpu_import.ca_file need gpu_import.api_url")]
    NoUrl,
}

impl ClusterSource {
    pub fn in_cluster() -> Self {
        Self::InCluster {
            account: PathBuf::from(SERVICE_ACCOUNT),
            host: std::env::var("KUBERNETES_SERVICE_HOST").ok(),
            port: std::env::var("KUBERNETES_SERVICE_PORT").ok(),
        }
    }

    pub fn from_config(config: Option<&GpuImportConfig>) -> Result<Self, ConfigProblem> {
        let Some(config) = config else {
            return Ok(Self::in_cluster());
        };
        match (&config.api_url, &config.token_file) {
            (None, None) if config.ca_file.is_none() => Ok(Self::in_cluster()),
            (None, _) => Err(ConfigProblem::NoUrl),
            (Some(_), None) => Err(ConfigProblem::NoTokenFile),
            (Some(url), Some(token_file)) => {
                if !url.starts_with("https://") {
                    return Err(ConfigProblem::NotHttps);
                }
                Ok(Self::Api {
                    url: url.trim_end_matches('/').to_owned(),
                    token_file: token_file.clone(),
                    ca_file: config.ca_file.clone(),
                })
            }
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::InCluster { .. } => "in_cluster",
            Self::Api { .. } => "rancher",
        }
    }

    fn endpoint(&self) -> Result<Endpoint, ClusterProblem> {
        match self {
            Self::InCluster {
                account,
                host,
                port,
            } => {
                let (Some(host), Some(port)) = (host, port) else {
                    return Err(ClusterProblem::NotConfigured(
                        "REVA AI Studio is not running inside Kubernetes (KUBERNETES_SERVICE_HOST is not set). Run it in the cluster with the studio-server service account, or set gpu_import.api_url and gpu_import.token_file in studio.toml.".to_owned(),
                    ));
                };
                let host = if host.contains(':') {
                    format!("[{host}]")
                } else {
                    host.clone()
                };
                Ok(Endpoint {
                    root: format!("https://{host}:{port}"),
                    token_file: account.join("token"),
                    ca_file: Some(account.join("ca.crt")),
                })
            }
            Self::Api {
                url,
                token_file,
                ca_file,
            } => Ok(Endpoint {
                root: url.clone(),
                token_file: token_file.clone(),
                ca_file: ca_file.clone(),
            }),
        }
    }
}

struct Endpoint {
    root: String,
    token_file: PathBuf,
    ca_file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterNode {
    pub name: String,
    pub ready: bool,
    pub cordoned: bool,
    pub gpu_count: u32,
    pub allocatable: u32,
    pub model: Option<String>,
    pub memory_gb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClusterProblem {
    #[error("{0}")]
    NotConfigured(String),
    #[error("{0}")]
    Unreachable(String),
    #[error(
        "The cluster refused the studio's access token (HTTP 401). Renew the service account token, or the Rancher token in the file named by gpu_import.token_file."
    )]
    Unauthorized,
    #[error(
        "The cluster does not let the studio list nodes (HTTP 403). Apply deploy/k8s/studio-server-rbac.yaml (ClusterRole with get and list on nodes, bound to the studio-server service account), or give the Rancher token read access to nodes."
    )]
    Forbidden,
    #[error(
        "The cluster answered, but no node reports NVIDIA GPUs (no nvidia.com/gpu capacity or nvidia.com/gpu.count label). Install the NVIDIA GPU Operator or device plugin with GPU feature discovery, then import again. You can still add GPUs by hand."
    )]
    NoGpus,
    #[error("The cluster gave an answer the studio could not read: {0}")]
    Unexpected(String),
}

impl ClusterProblem {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotConfigured(_) => "cluster_not_configured",
            Self::Unreachable(_) => "cluster_unreachable",
            Self::Unauthorized => "cluster_unauthorized",
            Self::Forbidden => "cluster_forbidden",
            Self::NoGpus => "cluster_no_gpus",
            Self::Unexpected(_) => "cluster_unexpected",
        }
    }
}

fn read_token(path: &Path) -> Result<String, ClusterProblem> {
    let token = std::fs::read_to_string(path).map_err(|error| {
        ClusterProblem::NotConfigured(format!(
            "The cluster access token file {} cannot be read ({}). Mount the service account token or the Rancher token secret there.",
            path.display(),
            error.kind()
        ))
    })?;
    let token = token.trim().to_owned();
    if token.is_empty() {
        return Err(ClusterProblem::NotConfigured(format!(
            "The cluster access token file {} is empty.",
            path.display()
        )));
    }
    Ok(token)
}

fn client(ca_file: Option<&Path>) -> Result<reqwest::Client, ClusterProblem> {
    let mut builder = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none());
    if let Some(path) = ca_file {
        let pem = std::fs::read(path).map_err(|error| {
            ClusterProblem::NotConfigured(format!(
                "The cluster CA file {} cannot be read ({}).",
                path.display(),
                error.kind()
            ))
        })?;
        let certificate = reqwest::Certificate::from_pem(&pem).map_err(|_| {
            ClusterProblem::NotConfigured(format!(
                "The cluster CA file {} is not a PEM certificate.",
                path.display()
            ))
        })?;
        builder = builder.add_root_certificate(certificate);
    }
    builder.build().map_err(|error| {
        ClusterProblem::Unexpected(format!("the HTTP client cannot be built: {error}"))
    })
}

pub async fn read_nodes(source: &ClusterSource) -> Result<Vec<ClusterNode>, ClusterProblem> {
    let endpoint = source.endpoint()?;
    let token = read_token(&endpoint.token_file)?;
    let http = client(endpoint.ca_file.as_deref())?;
    let url = format!("{}/api/v1/nodes", endpoint.root);
    let mut nodes = Vec::new();
    let mut next: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut query = vec![("limit", PAGE.to_owned())];
        if let Some(token) = &next {
            query.push(("continue", token.clone()));
        }
        let response = http
            .get(&url)
            .bearer_auth(&token)
            .query(&query)
            .send()
            .await
            .map_err(|error| {
                ClusterProblem::Unreachable(format!(
                    "The Kubernetes API at {} cannot be reached ({}). Check that the studio runs in the cluster, or that gpu_import.api_url points at the Rancher cluster API and the network allows it.",
                    endpoint.root,
                    reason_of(&error)
                ))
            })?;
        match response.status() {
            StatusCode::UNAUTHORIZED => return Err(ClusterProblem::Unauthorized),
            StatusCode::FORBIDDEN => return Err(ClusterProblem::Forbidden),
            status if status.is_redirection() => {
                return Err(ClusterProblem::Unexpected(format!(
                    "the Kubernetes API at {} answered with a redirect (HTTP {}); the studio does not follow redirects with its token. Set gpu_import.api_url to the cluster API address itself, such as https://<rancher>/k8s/clusters/<cluster-id>",
                    endpoint.root,
                    status.as_u16()
                )));
            }
            status if !status.is_success() => {
                return Err(ClusterProblem::Unreachable(format!(
                    "The Kubernetes API at {} answered HTTP {} to the node list.",
                    endpoint.root,
                    status.as_u16()
                )));
            }
            _ => {}
        }
        let page: Value = response
            .json()
            .await
            .map_err(|_| ClusterProblem::Unexpected("the node list is not JSON".to_owned()))?;
        let items = page
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| ClusterProblem::Unexpected("the node list has no items".to_owned()))?;
        nodes.extend(items.iter().filter_map(node_of));
        next = page
            .pointer("/metadata/continue")
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty())
            .map(str::to_owned);
        if next.is_none() {
            break;
        }
    }
    nodes.sort_by(|left, right| left.name.cmp(&right.name));
    if nodes.iter().all(|node| node.gpu_count == 0) {
        return Err(ClusterProblem::NoGpus);
    }
    Ok(nodes)
}

fn reason_of(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timed out"
    } else if error.is_connect() {
        "connection failed"
    } else {
        "request failed"
    }
}

fn whole(text: &str) -> Option<u32> {
    text.trim().parse::<u32>().ok()
}

pub fn node_of(item: &Value) -> Option<ClusterNode> {
    let name = item.pointer("/metadata/name")?.as_str()?.to_owned();
    let labels = item.pointer("/metadata/labels");
    let label = |key: &str| {
        labels
            .and_then(|labels| labels.get(key))
            .and_then(Value::as_str)
    };
    let resource = |section: &str| {
        item.pointer(&format!("/status/{section}"))
            .and_then(|map| map.get(GPU_RESOURCE))
            .and_then(Value::as_str)
            .and_then(whole)
    };
    let capacity = resource("capacity");
    let gpu_count = capacity
        .or_else(|| label(COUNT_LABEL).and_then(whole))
        .unwrap_or(0);
    let allocatable = resource("allocatable").unwrap_or(gpu_count);
    let ready = item
        .pointer("/status/conditions")
        .and_then(Value::as_array)
        .is_some_and(|conditions| {
            conditions.iter().any(|condition| {
                condition.get("type").and_then(Value::as_str) == Some("Ready")
                    && condition.get("status").and_then(Value::as_str) == Some("True")
            })
        });
    let cordoned = item
        .pointer("/spec/unschedulable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let memory_gb = label(MEMORY_LABEL)
        .and_then(|text| text.trim().parse::<u64>().ok())
        .filter(|mib| *mib > 0)
        .map(|mib| u32::try_from(mib.saturating_add(512) / 1024).unwrap_or(u32::MAX));
    Some(ClusterNode {
        name,
        ready,
        cordoned,
        gpu_count,
        allocatable,
        model: label(PRODUCT_LABEL).map(str::to_owned),
        memory_gb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_counts_labels_and_state() {
        let node = node_of(&json!({
            "metadata": {"name": "gpu-1", "labels": {
                PRODUCT_LABEL: "NVIDIA-H100-NVL", MEMORY_LABEL: "95830", COUNT_LABEL: "2"
            }},
            "spec": {"unschedulable": true},
            "status": {
                "capacity": {GPU_RESOURCE: "2"},
                "allocatable": {GPU_RESOURCE: "1"},
                "conditions": [{"type": "Ready", "status": "False"}]
            }
        }));
        assert_eq!(
            node,
            Some(ClusterNode {
                name: "gpu-1".to_owned(),
                ready: false,
                cordoned: true,
                gpu_count: 2,
                allocatable: 1,
                model: Some("NVIDIA-H100-NVL".to_owned()),
                memory_gb: Some(94),
            })
        );
    }

    #[test]
    fn count_label_is_used_without_capacity() {
        let node = node_of(&json!({
            "metadata": {"name": "gpu-2", "labels": {COUNT_LABEL: "4"}},
            "status": {"conditions": [{"type": "Ready", "status": "True"}]}
        }));
        assert_eq!(
            node.map(|node| (node.gpu_count, node.ready)),
            Some((4, true))
        );
    }

    #[test]
    fn config_needs_https_and_a_token_file() {
        let config = |url: Option<&str>, token: Option<&str>| GpuImportConfig {
            api_url: url.map(str::to_owned),
            token_file: token.map(PathBuf::from),
            ca_file: None,
        };
        assert_eq!(
            ClusterSource::from_config(Some(&config(Some("http://rancher"), Some("/t")))),
            Err(ConfigProblem::NotHttps)
        );
        assert_eq!(
            ClusterSource::from_config(Some(&config(Some("https://rancher"), None))),
            Err(ConfigProblem::NoTokenFile)
        );
        assert_eq!(
            ClusterSource::from_config(Some(&config(None, Some("/t")))),
            Err(ConfigProblem::NoUrl)
        );
        assert_eq!(
            ClusterSource::from_config(Some(&config(
                Some("https://rancher.example.org/k8s/clusters/c-1/"),
                Some("/t")
            )))
            .map(|source| source.label()),
            Ok("rancher")
        );
    }

    #[tokio::test]
    async fn outside_the_cluster_says_what_to_set() {
        let source = ClusterSource::InCluster {
            account: PathBuf::from(SERVICE_ACCOUNT),
            host: None,
            port: None,
        };
        let problem = read_nodes(&source).await.err();
        assert_eq!(
            problem.as_ref().map(ClusterProblem::code),
            Some("cluster_not_configured")
        );
    }
}
