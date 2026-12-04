use std::time::Duration;

use reqwest::{Response, StatusCode, redirect};
use serde::{Deserialize, Serialize};
use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 5;
const MAX_MESSAGE_CHARS: usize = 300;

pub(crate) struct Credentials<'a> {
    pub(crate) username: &'a str,
    pub(crate) key: &'a str,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Failure {
    #[error("Kaggle did not accept the username and API key")]
    Unauthorised,
    #[error("Kaggle refused: {0}")]
    Forbidden(String),
    #[error("Kaggle has nothing at that address")]
    Missing,
    #[error("Kaggle asked the studio to slow down")]
    Busy,
    #[error("Kaggle could not be reached: {0}")]
    Unreachable(String),
    #[error("Kaggle answered unexpectedly: {0}")]
    Upstream(String),
}

impl From<reqwest::Error> for Failure {
    fn from(error: reqwest::Error) -> Self {
        if error.is_connect() || error.is_timeout() || error.is_request() {
            Self::Unreachable(error.without_url().to_string())
        } else {
            Self::Upstream(error.without_url().to_string())
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DatasetSummary {
    #[serde(rename = "ref")]
    pub(crate) reference: String,
    #[serde(default)]
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) subtitle: Option<String>,
    #[serde(default, alias = "total_bytes")]
    pub(crate) total_bytes: Option<u64>,
    #[serde(default, alias = "license_name")]
    pub(crate) license_name: Option<String>,
    #[serde(default, alias = "last_updated")]
    pub(crate) last_updated: Option<String>,
    #[serde(default, alias = "download_count")]
    pub(crate) download_count: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Push<'a> {
    pub(crate) slug: &'a str,
    pub(crate) new_title: &'a str,
    pub(crate) text: &'a str,
    pub(crate) language: &'a str,
    pub(crate) kernel_type: &'a str,
    pub(crate) is_private: bool,
    #[serde(flatten)]
    pub(crate) machine: Machine,
    pub(crate) dataset_data_sources: &'a [String],
    pub(crate) competition_data_sources: &'a [String],
    pub(crate) kernel_data_sources: &'a [String],
    pub(crate) model_data_sources: &'a [String],
    pub(crate) category_ids: &'a [String],
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Machine {
    pub(crate) enable_gpu: bool,
    pub(crate) enable_tpu: bool,
    pub(crate) enable_internet: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Pushed {
    #[serde(default)]
    pub(crate) url: Option<String>,
    #[serde(default, alias = "version_number")]
    pub(crate) version_number: Option<i32>,
    #[serde(default)]
    pub(crate) error: Option<String>,
    #[serde(default, alias = "invalid_dataset_sources")]
    pub(crate) invalid_dataset_sources: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct KernelStatus {
    pub(crate) status: String,
    #[serde(default, alias = "failure_message")]
    pub(crate) failure_message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OutputFile {
    pub(crate) url: String,
    #[serde(alias = "file_name")]
    pub(crate) file_name: String,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Output {
    #[serde(default)]
    pub(crate) files: Vec<OutputFile>,
    #[serde(default)]
    pub(crate) log: Option<String>,
}

pub(crate) struct Kaggle {
    base: Url,
    http: reqwest::Client,
    downloads: reqwest::Client,
}

pub(crate) fn short(text: &str) -> String {
    let text = text.trim();
    let mut kept: String = text.chars().take(MAX_MESSAGE_CHARS).collect();
    if kept.len() < text.len() {
        kept.push('…');
    }
    kept
}

#[derive(Deserialize)]
struct Refusal {
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

async fn refusal(response: Response) -> String {
    let text = response.text().await.unwrap_or_default();
    match serde_json::from_str::<Refusal>(&text) {
        Ok(
            Refusal {
                message: Some(message),
                ..
            }
            | Refusal {
                error: Some(message),
                ..
            },
        ) => short(&message),
        _ => short(&text),
    }
}

async fn checked(response: Response) -> Result<Response, Failure> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    Err(match status {
        StatusCode::UNAUTHORIZED => Failure::Unauthorised,
        StatusCode::FORBIDDEN => Failure::Forbidden(refusal(response).await),
        StatusCode::NOT_FOUND => Failure::Missing,
        StatusCode::TOO_MANY_REQUESTS => Failure::Busy,
        _ => Failure::Upstream(format!("{status}: {}", refusal(response).await)),
    })
}

impl Kaggle {
    pub(crate) fn new(base: Url) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(CALL_TIMEOUT)
            .redirect(redirect::Policy::none())
            .build()?;
        let downloads = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(redirect::Policy::limited(MAX_REDIRECTS))
            .build()?;
        Ok(Self {
            base,
            http,
            downloads,
        })
    }

    fn address(&self, path: &[&str]) -> Result<Url, Failure> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|()| Failure::Upstream("the Kaggle address cannot hold a path".to_owned()))?
            .pop_if_empty()
            .extend(path);
        Ok(url)
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(
        &self,
        credentials: &Credentials<'_>,
        url: Url,
    ) -> Result<T, Failure> {
        let response = self
            .http
            .get(url)
            .basic_auth(credentials.username, Some(credentials.key))
            .send()
            .await?;
        Ok(checked(response).await?.json().await?)
    }

    pub(crate) async fn check(&self, credentials: &Credentials<'_>) -> Result<(), Failure> {
        let mut url = self.address(&["datasets", "list"])?;
        url.query_pairs_mut()
            .append_pair("user", credentials.username)
            .append_pair("page", "1");
        let _: serde_json::Value = self.get_json(credentials, url).await?;
        Ok(())
    }

    pub(crate) async fn search(
        &self,
        credentials: &Credentials<'_>,
        search: &str,
        page: u32,
    ) -> Result<Vec<DatasetSummary>, Failure> {
        let mut url = self.address(&["datasets", "list"])?;
        url.query_pairs_mut()
            .append_pair("search", search)
            .append_pair("page", &page.to_string())
            .append_pair("sortBy", "hottest");
        self.get_json(credentials, url).await
    }

    pub(crate) async fn view(
        &self,
        credentials: &Credentials<'_>,
        owner: &str,
        slug: &str,
    ) -> Result<DatasetSummary, Failure> {
        let url = self.address(&["datasets", "view", owner, slug])?;
        self.get_json(credentials, url).await
    }

    pub(crate) async fn download(
        &self,
        credentials: &Credentials<'_>,
        owner: &str,
        slug: &str,
    ) -> Result<Response, Failure> {
        let url = self.address(&["datasets", "download", owner, slug])?;
        let response = self
            .downloads
            .get(url)
            .basic_auth(credentials.username, Some(credentials.key))
            .send()
            .await?;
        checked(response).await
    }

    pub(crate) async fn push(
        &self,
        credentials: &Credentials<'_>,
        push: &Push<'_>,
    ) -> Result<Pushed, Failure> {
        let url = self.address(&["kernels", "push"])?;
        let response = self
            .http
            .post(url)
            .basic_auth(credentials.username, Some(credentials.key))
            .json(push)
            .send()
            .await?;
        Ok(checked(response).await?.json().await?)
    }

    fn kernel_address(&self, what: &str, owner: &str, slug: &str) -> Result<Url, Failure> {
        let mut url = self.address(&["kernels", what])?;
        url.query_pairs_mut()
            .append_pair("userName", owner)
            .append_pair("kernelSlug", slug);
        Ok(url)
    }

    pub(crate) async fn status(
        &self,
        credentials: &Credentials<'_>,
        owner: &str,
        slug: &str,
    ) -> Result<KernelStatus, Failure> {
        let url = self.kernel_address("status", owner, slug)?;
        self.get_json(credentials, url).await
    }

    pub(crate) async fn output(
        &self,
        credentials: &Credentials<'_>,
        owner: &str,
        slug: &str,
    ) -> Result<Output, Failure> {
        let url = self.kernel_address("output", owner, slug)?;
        self.get_json(credentials, url).await
    }

    pub(crate) async fn fetch(&self, address: &str) -> Result<Response, Failure> {
        let url = Url::parse(address)
            .map_err(|_| Failure::Upstream("an output file has no usable address".to_owned()))?;
        if url.scheme() != "https" && url.origin() != self.base.origin() {
            return Err(Failure::Upstream(
                "an output file is not on a secure address".to_owned(),
            ));
        }
        let response = self.downloads.get(url).send().await?;
        checked(response).await
    }
}
