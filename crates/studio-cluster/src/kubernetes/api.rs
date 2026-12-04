use std::fmt;
use std::time::Duration;

use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use studio_auth::secret::SecretString;
use studio_compute::names::Namespace;
use studio_compute::provider::ComputeError;
use url::Url;

use super::namespaces::Admitted;
use super::objects::Status;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy)]
pub enum Resource {
    Nodes,
    Pods,
    Jobs,
}

impl Resource {
    fn plural(self) -> &'static str {
        match self {
            Self::Nodes => "nodes",
            Self::Pods => "pods",
            Self::Jobs => "jobs",
        }
    }

    fn group_path(self) -> &'static str {
        match self {
            Self::Nodes | Self::Pods => "api/v1",
            Self::Jobs => "apis/batch/v1",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Scope<'a> {
    Cluster,
    Namespace(Admitted<'a>),
    Watched(&'a Namespace),
}

impl fmt::Display for Scope<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cluster => formatter.write_str("the cluster"),
            Self::Namespace(admitted) => write!(formatter, "namespace `{}`", admitted.namespace()),
            Self::Watched(namespace) => write!(formatter, "namespace `{namespace}`"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Verb {
    List,
    Get,
    Create,
    Delete,
}

impl Verb {
    fn method(self) -> Method {
        match self {
            Self::List | Self::Get => Method::GET,
            Self::Create => Method::POST,
            Self::Delete => Method::DELETE,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Get => "get",
            Self::Create => "create",
            Self::Delete => "delete",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Action<'a> {
    verb: Verb,
    resource: Resource,
    scope: Scope<'a>,
    name: Option<&'a str>,
}

impl<'a> Action<'a> {
    pub fn list(resource: Resource, scope: Scope<'a>) -> Self {
        Self {
            verb: Verb::List,
            resource,
            scope,
            name: None,
        }
    }

    pub fn get(resource: Resource, namespace: Admitted<'a>, name: &'a str) -> Self {
        Self {
            verb: Verb::Get,
            resource,
            scope: Scope::Namespace(namespace),
            name: Some(name),
        }
    }

    pub fn create(resource: Resource, namespace: Admitted<'a>) -> Self {
        Self {
            verb: Verb::Create,
            resource,
            scope: Scope::Namespace(namespace),
            name: None,
        }
    }

    pub fn delete(resource: Resource, namespace: Admitted<'a>, name: &'a str) -> Self {
        Self {
            verb: Verb::Delete,
            resource,
            scope: Scope::Namespace(namespace),
            name: Some(name),
        }
    }

    fn path(&self) -> String {
        let mut path = self.resource.group_path().to_owned();
        let namespace = match self.scope {
            Scope::Cluster => None,
            Scope::Namespace(admitted) => Some(admitted.namespace()),
            Scope::Watched(namespace) => Some(namespace),
        };
        if let Some(namespace) = namespace {
            path.push_str("/namespaces/");
            path.push_str(namespace.as_str());
        }
        path.push('/');
        path.push_str(self.resource.plural());
        if let Some(name) = self.name {
            path.push('/');
            path.push_str(name);
        }
        path
    }

    fn forbidden(&self) -> ComputeError {
        ComputeError::Forbidden {
            verb: self.verb.as_str().to_owned(),
            resource: self.resource.plural().to_owned(),
            scope: self.scope.to_string(),
        }
    }

    fn unavailable(&self, cause: impl fmt::Display) -> ComputeError {
        ComputeError::Unavailable(format!("{self}: {cause}"))
    }
}

impl fmt::Display for Action<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} {}",
            self.verb.as_str(),
            self.resource.plural()
        )?;
        if let Some(name) = self.name {
            write!(formatter, " `{name}`")?;
        }
        write!(formatter, " in {}", self.scope)
    }
}

pub enum Reply<T> {
    Body(T),
    Missing,
    Conflict,
}

impl<T> Reply<T> {
    pub fn found(self) -> Option<T> {
        match self {
            Self::Body(body) => Some(body),
            Self::Missing | Self::Conflict => None,
        }
    }
}

pub struct ApiClient {
    http: Client,
    root: String,
    token: SecretString,
}

impl ApiClient {
    pub fn new(root: &Url, token: SecretString) -> Result<Self, reqwest::Error> {
        let http = Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()?;
        Ok(Self {
            http,
            root: root.as_str().trim_end_matches('/').to_owned(),
            token,
        })
    }

    pub async fn fetch<T: DeserializeOwned>(
        &self,
        action: &Action<'_>,
        query: &[(&str, &str)],
    ) -> Result<Reply<T>, ComputeError> {
        self.send(self.request(action).query(query), action).await
    }

    pub async fn listed<T: DeserializeOwned>(
        &self,
        action: &Action<'_>,
        query: &[(&str, &str)],
    ) -> Result<T, ComputeError> {
        match self.fetch(action, query).await? {
            Reply::Body(body) => Ok(body),
            Reply::Missing | Reply::Conflict => {
                Err(action.unavailable(
                    "the API answered 404; check base_url and kubernetes_path under [compute] in studio.toml",
                ))
            }
        }
    }

    pub async fn submit<B: Serialize, T: DeserializeOwned>(
        &self,
        action: &Action<'_>,
        body: &B,
    ) -> Result<Reply<T>, ComputeError> {
        self.send(self.request(action).json(body), action).await
    }

    fn request(&self, action: &Action<'_>) -> RequestBuilder {
        let url = format!("{}/{}", self.root, action.path());
        self.http
            .request(action.verb.method(), url)
            .bearer_auth(self.token.expose())
    }

    async fn send<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
        action: &Action<'_>,
    ) -> Result<Reply<T>, ComputeError> {
        let response = request
            .send()
            .await
            .map_err(|error| action.unavailable(error))?;
        match response.status() {
            status if status.is_success() => response
                .json()
                .await
                .map(Reply::Body)
                .map_err(|error| action.unavailable(error)),
            StatusCode::NOT_FOUND => Ok(Reply::Missing),
            StatusCode::CONFLICT => Ok(Reply::Conflict),
            StatusCode::UNAUTHORIZED => Err(ComputeError::Unauthenticated),
            StatusCode::FORBIDDEN => Err(action.forbidden()),
            StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => {
                Err(ComputeError::Rejected(message(response).await))
            }
            status => {
                Err(action.unavailable(format_args!("HTTP {status}: {}", message(response).await)))
            }
        }
    }
}

async fn message(response: Response) -> String {
    response
        .json::<Status>()
        .await
        .map(|status| status.message)
        .unwrap_or_default()
}
