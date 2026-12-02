mod model;

use reqwest::{Client, Method, RequestBuilder};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use studio_auth::secret::SecretString;
use url::Url;

use crate::kubernetes::ClusterError;
use crate::kubernetes::client::{checked, http_client, read, unavailable};
use crate::kubernetes::kind::segment;

pub use model::{
    ClusterInfo, ClusterVersion, GlobalRoleBinding, Project, ProjectRoleBinding, TokenMetadata,
    User,
};

const MOST_PAGES: usize = 20;

#[derive(Deserialize)]
struct Collection<T> {
    data: Vec<T>,
    #[serde(default)]
    pagination: Option<Pagination>,
}

#[derive(Deserialize)]
struct Pagination {
    #[serde(default)]
    next: Option<String>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BindingFilter<'a> {
    pub project_id: Option<&'a str>,
    pub user_id: Option<&'a str>,
}

pub struct RancherClient {
    http: Client,
    root: String,
    token: SecretString,
}

impl RancherClient {
    pub fn new(rancher_url: &Url, token: SecretString) -> Result<Self, reqwest::Error> {
        Ok(Self {
            http: http_client()?,
            root: format!("{}/v3", rancher_url.as_str().trim_end_matches('/')),
            token,
        })
    }

    pub async fn users(&self, username: Option<&str>) -> Result<Vec<User>, ClusterError> {
        let query: Vec<_> = username
            .map(|name| ("username", name))
            .into_iter()
            .collect();
        self.collection("users", &query).await
    }

    pub async fn global_role_bindings(
        &self,
        user_id: Option<&str>,
    ) -> Result<Vec<GlobalRoleBinding>, ClusterError> {
        let query: Vec<_> = user_id.map(|id| ("userId", id)).into_iter().collect();
        self.collection("globalrolebindings", &query).await
    }

    pub async fn project_role_bindings(
        &self,
        filter: BindingFilter<'_>,
    ) -> Result<Vec<ProjectRoleBinding>, ClusterError> {
        let query: Vec<_> = [
            filter.project_id.map(|id| ("projectId", id)),
            filter.user_id.map(|id| ("userId", id)),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.collection("projectroletemplatebindings", &query).await
    }

    pub async fn projects(&self, cluster_id: &str) -> Result<Vec<Project>, ClusterError> {
        self.collection("projects", &[("clusterId", cluster_id)])
            .await
    }

    pub async fn cluster(&self, cluster_id: &str) -> Result<Option<ClusterInfo>, ClusterError> {
        let request = format!("read Rancher cluster `{cluster_id}`");
        let path = format!("clusters/{}", segment(cluster_id)?);
        match checked(self.send(Method::GET, &path, &request).await?, &request).await? {
            Some(response) => read(Some(response), &request).await.map(Some),
            None => Ok(None),
        }
    }

    pub async fn tokens(&self) -> Result<Vec<TokenMetadata>, ClusterError> {
        self.collection("tokens", &[]).await
    }

    pub async fn delete_token(&self, name: &str) -> Result<bool, ClusterError> {
        let request = format!("delete Rancher access key `{name}`");
        let path = format!("tokens/{}", segment(name)?);
        let response = self.send(Method::DELETE, &path, &request).await?;
        Ok(checked(response, &request).await?.is_some())
    }

    async fn collection<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<T>, ClusterError> {
        let request = format!("list Rancher {path}");
        let mut page: Collection<T> = self
            .page(self.call(Method::GET, path).query(query), &request)
            .await?;
        let mut items = std::mem::take(&mut page.data);
        for _ in 1..MOST_PAGES {
            let Some(next) = page.pagination.and_then(|pagination| pagination.next) else {
                return Ok(items);
            };
            if !next.starts_with(&self.root) {
                return Err(unavailable(
                    &request,
                    "Rancher pointed the next page at another address",
                ));
            }
            page = self
                .page(self.authorised(self.http.get(next)), &request)
                .await?;
            items.append(&mut page.data);
        }
        Ok(items)
    }

    async fn page<T: DeserializeOwned>(
        &self,
        call: RequestBuilder,
        request: &str,
    ) -> Result<Collection<T>, ClusterError> {
        let response = call
            .send()
            .await
            .map_err(|error| unavailable(request, error))?;
        read(checked(response, request).await?, request).await
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        request: &str,
    ) -> Result<reqwest::Response, ClusterError> {
        self.call(method, path)
            .send()
            .await
            .map_err(|error| unavailable(request, error))
    }

    fn call(&self, method: Method, path: &str) -> RequestBuilder {
        self.authorised(self.http.request(method, format!("{}/{path}", self.root)))
    }

    fn authorised(&self, call: RequestBuilder) -> RequestBuilder {
        call.bearer_auth(self.token.expose())
    }
}
