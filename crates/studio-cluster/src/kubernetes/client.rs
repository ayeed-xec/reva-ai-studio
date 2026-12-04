use std::time::Duration;

use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use studio_auth::secret::SecretString;
use thiserror::Error;
use url::Url;

use super::kind::{Kind, segment};
use super::objects::{List, Status};
use super::service::ServiceRef;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PROXY_TIMEOUT: Duration = Duration::from_secs(90);
const FIELD_MANAGER: &str = "reva-ai-studio";
const MERGE_PATCH: &str = "application/merge-patch+json";
const APPLY_PATCH: &str = "application/apply-patch+yaml";

#[derive(Debug, Error)]
pub enum ClusterError {
    #[error("{0}")]
    Invalid(String),
    #[error(
        "the cluster refused REVA AI Studio's access key; ask the cluster administrator to renew the token in the file named by token_file under [clusterops]"
    )]
    Unauthenticated,
    #[error(
        "REVA AI Studio's access key may not {0}; ask the cluster administrator to grant that permission"
    )]
    Forbidden(String),
    #[error("{request} was refused because the object changed in the meantime: {message}")]
    Changed { request: String, message: String },
    #[error("the cluster refused to {request}: {message}")]
    Rejected { request: String, message: String },
    #[error("the cluster could not {request}: {cause}")]
    Unavailable { request: String, cause: String },
}

#[derive(Debug, Clone, Copy)]
pub struct ObjectRef<'a> {
    pub kind: Kind,
    pub namespace: Option<&'a str>,
    pub name: &'a str,
}

impl ObjectRef<'_> {
    fn path(&self) -> Result<String, ClusterError> {
        self.kind.path(self.namespace, Some(self.name))
    }

    fn describe(&self, verb: &str) -> String {
        match self.namespace {
            Some(namespace) => format!("{verb} {} `{}` in `{namespace}`", self.kind, self.name),
            None => format!("{verb} {} `{}`", self.kind, self.name),
        }
    }
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Preconditions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    #[serde(rename = "resourceVersion", skip_serializing_if = "Option::is_none")]
    pub resource_version: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct Removal {
    pub preconditions: Preconditions,
    pub grace_period_seconds: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Eviction {
    Evicted,
    Gone,
    Blocked(String),
}

#[derive(Debug, Clone, Copy)]
pub struct PodPort<'a> {
    pub namespace: &'a str,
    pub pod: &'a str,
    pub port: u16,
}

pub struct PodCall<'a> {
    pub method: Method,
    pub path: &'a str,
    pub query: &'a [(&'a str, &'a str)],
    pub headers: &'a [(&'a str, &'a str)],
    pub body: Option<Vec<u8>>,
}

pub struct ClusterClient {
    http: Client,
    root: String,
    token: SecretString,
}

impl ClusterClient {
    pub fn new(root: &Url, token: SecretString) -> Result<Self, reqwest::Error> {
        Ok(Self {
            http: http_client()?,
            root: root.as_str().trim_end_matches('/').to_owned(),
            token,
        })
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    pub async fn list<T: DeserializeOwned>(
        &self,
        kind: Kind,
        namespace: Option<&str>,
        query: &[(&str, &str)],
    ) -> Result<Vec<T>, ClusterError> {
        let request = format!("list {kind}");
        let path = kind.path(namespace, None)?;
        let response = self.call(Method::GET, &path).query(query);
        let list: List<T> = read(self.send(response, &request).await?, &request).await?;
        Ok(list.items)
    }

    pub async fn get<T: DeserializeOwned>(
        &self,
        object: ObjectRef<'_>,
    ) -> Result<Option<T>, ClusterError> {
        let request = object.describe("read");
        let response = self.send(self.call(Method::GET, &object.path()?), &request);
        match response.await? {
            Some(response) => read(Some(response), &request).await.map(Some),
            None => Ok(None),
        }
    }

    pub async fn patch(&self, object: ObjectRef<'_>, patch: &Value) -> Result<Value, ClusterError> {
        let request = object.describe("change");
        let call = self
            .call(Method::PATCH, &object.path()?)
            .header(CONTENT_TYPE, MERGE_PATCH)
            .body(patch.to_string());
        read(self.send(call, &request).await?, &request).await
    }

    pub async fn create(
        &self,
        kind: Kind,
        namespace: Option<&str>,
        body: &Value,
    ) -> Result<Value, ClusterError> {
        let request = format!("create {kind}");
        let call = self
            .call(Method::POST, &kind.path(namespace, None)?)
            .json(body);
        read(self.send(call, &request).await?, &request).await
    }

    pub async fn apply(
        &self,
        object: ObjectRef<'_>,
        desired: &Value,
    ) -> Result<Value, ClusterError> {
        let request = object.describe("apply");
        let call = self
            .call(Method::PATCH, &object.path()?)
            .query(&[("fieldManager", FIELD_MANAGER), ("force", "true")])
            .header(CONTENT_TYPE, APPLY_PATCH)
            .body(desired.to_string());
        read(self.send(call, &request).await?, &request).await
    }

    pub async fn apply_yaml(
        &self,
        object: ObjectRef<'_>,
        manifest: &str,
    ) -> Result<Value, ClusterError> {
        let request = object.describe("start");
        let call = self
            .call(Method::PATCH, &object.path()?)
            .query(&[("fieldManager", FIELD_MANAGER)])
            .header(CONTENT_TYPE, APPLY_PATCH)
            .body(manifest.to_owned());
        read(self.send(call, &request).await?, &request).await
    }

    pub async fn delete(
        &self,
        object: ObjectRef<'_>,
        removal: &Removal,
    ) -> Result<bool, ClusterError> {
        let request = object.describe("delete");
        let mut options = json!({
            "kind": "DeleteOptions",
            "apiVersion": "v1",
            "preconditions": removal.preconditions,
        });
        if let Some(grace) = removal.grace_period_seconds {
            options["gracePeriodSeconds"] = json!(grace);
        }
        let call = self.call(Method::DELETE, &object.path()?).json(&options);
        Ok(self.send(call, &request).await?.is_some())
    }

    pub async fn evict(&self, namespace: &str, pod: &str) -> Result<Eviction, ClusterError> {
        let object = ObjectRef {
            kind: Kind::PODS,
            namespace: Some(namespace),
            name: pod,
        };
        let request = object.describe("evict");
        let body = json!({
            "apiVersion": "policy/v1",
            "kind": "Eviction",
            "metadata": { "name": pod, "namespace": namespace },
        });
        let path = format!("{}/eviction", object.path()?);
        let response = self
            .call(Method::POST, &path)
            .json(&body)
            .send()
            .await
            .map_err(|error| unavailable(&request, error))?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            return Ok(Eviction::Blocked(message(response).await));
        }
        Ok(match checked(response, &request).await? {
            Some(_) => Eviction::Evicted,
            None => Eviction::Gone,
        })
    }

    pub async fn logs(
        &self,
        namespace: &str,
        pod: &str,
        container: Option<&str>,
        tail_lines: u32,
    ) -> Result<Option<String>, ClusterError> {
        let object = ObjectRef {
            kind: Kind::PODS,
            namespace: Some(namespace),
            name: pod,
        };
        let request = object.describe("read the log of");
        let lines = tail_lines.to_string();
        let mut query = vec![("tailLines", lines.as_str())];
        if let Some(container) = container {
            query.push(("container", segment(container)?));
        }
        let call = self
            .call(Method::GET, &format!("{}/log", object.path()?))
            .query(&query);
        match self.send(call, &request).await? {
            Some(response) => response
                .text()
                .await
                .map(Some)
                .map_err(|error| unavailable(&request, error)),
            None => Ok(None),
        }
    }

    pub async fn service_get<T: DeserializeOwned>(
        &self,
        service: &ServiceRef,
        path: &str,
    ) -> Result<T, ClusterError> {
        let request = format!("read {path} from {service}");
        let call = self.call(Method::GET, &format!("{}{path}", service.proxy_path()));
        read(self.send(call, &request).await?, &request).await
    }

    pub async fn pod_proxy(
        &self,
        target: &PodPort<'_>,
        call: PodCall<'_>,
    ) -> Result<Option<String>, ClusterError> {
        let object = ObjectRef {
            kind: Kind::PODS,
            namespace: Some(target.namespace),
            name: target.pod,
        };
        let request = format!("reach {} on port {}", target.pod, target.port);
        let path = format!(
            "{}:{}/proxy/{}",
            object.path()?,
            target.port,
            segment(call.path)?
        );
        let mut builder = self
            .call(call.method, &path)
            .query(call.query)
            .timeout(PROXY_TIMEOUT);
        for (name, value) in call.headers {
            builder = builder.header(*name, *value);
        }
        if let Some(body) = call.body {
            builder = builder.body(body);
        }
        match self.send(builder, &request).await? {
            Some(response) => response
                .text()
                .await
                .map(Some)
                .map_err(|error| unavailable(&request, error)),
            None => Ok(None),
        }
    }

    fn call(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}/{path}", self.root))
            .bearer_auth(self.token.expose())
    }

    async fn send(
        &self,
        call: RequestBuilder,
        request: &str,
    ) -> Result<Option<Response>, ClusterError> {
        let response = call
            .send()
            .await
            .map_err(|error| unavailable(request, error))?;
        checked(response, request).await
    }
}

pub(crate) fn http_client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
}

pub(crate) async fn checked(
    response: Response,
    request: &str,
) -> Result<Option<Response>, ClusterError> {
    let request = request.to_owned();
    match response.status() {
        status if status.is_success() => Ok(Some(response)),
        StatusCode::NOT_FOUND => Ok(None),
        StatusCode::UNAUTHORIZED => Err(ClusterError::Unauthenticated),
        StatusCode::FORBIDDEN => Err(ClusterError::Forbidden(request)),
        StatusCode::CONFLICT => Err(ClusterError::Changed {
            request,
            message: message(response).await,
        }),
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => Err(ClusterError::Rejected {
            request,
            message: message(response).await,
        }),
        status => Err(ClusterError::Unavailable {
            cause: format!("HTTP {status}: {}", message(response).await),
            request,
        }),
    }
}

pub(crate) async fn read<T: DeserializeOwned>(
    response: Option<Response>,
    request: &str,
) -> Result<T, ClusterError> {
    let response = response.ok_or_else(|| ClusterError::Unavailable {
        request: request.to_owned(),
        cause: "the API answered 404; check the cluster address under [clusterops]".to_owned(),
    })?;
    response
        .json()
        .await
        .map_err(|error| unavailable(request, error))
}

pub(crate) fn unavailable(request: &str, cause: impl std::fmt::Display) -> ClusterError {
    ClusterError::Unavailable {
        request: request.to_owned(),
        cause: cause.to_string(),
    }
}

async fn message(response: Response) -> String {
    response
        .json::<Status>()
        .await
        .map(|status| status.message)
        .unwrap_or_default()
}
