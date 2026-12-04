use std::time::Duration;

use axum::body::Bytes;
use futures::{Stream, StreamExt, TryStreamExt};
use reqwest::{StatusCode, header};
use serde::Deserialize;
use url::Url;

use super::check::ModelFile;

const LONGEST_REPOSITORY_PART: usize = 96;
const LONGEST_REVISION: usize = 64;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const LISTING_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository(String);

impl Repository {
    pub fn new(name: &str) -> Option<Self> {
        let name = name.trim();
        name.split_once('/')
            .is_some_and(|(owner, model)| {
                [owner, model]
                    .iter()
                    .all(|part| part.len() <= LONGEST_REPOSITORY_PART && plain_name(part))
            })
            .then(|| Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision(String);

impl Revision {
    pub fn new(name: Option<&str>) -> Option<Self> {
        let name = name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("main");
        (name.len() <= LONGEST_REVISION && plain_name(name)).then(|| Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn plain_name(name: &str) -> bool {
    name.bytes()
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        && !name.contains("..")
}

#[derive(Debug, thiserror::Error)]
pub enum HubError {
    #[error(
        "Hugging Face has no model {0} that this token can read. Check the name, or save a token that can read it."
    )]
    NotFound(String),
    #[error(
        "Hugging Face refused the token, or the model needs you to accept its licence on its page first."
    )]
    Refused,
    #[error(
        "Hugging Face could not be reached just now ({0}). The download tries again by itself."
    )]
    Unavailable(String),
}

#[derive(Clone)]
pub struct Hub {
    http: reqwest::Client,
    base: Url,
}

#[derive(Deserialize)]
struct TreeEntry {
    #[serde(rename = "type")]
    kind: String,
    path: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    lfs: Option<LfsEntry>,
}

#[derive(Deserialize)]
struct LfsEntry {
    size: u64,
}

impl Hub {
    pub fn new(base: Url) -> Result<Self, HubError> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|error| HubError::Unavailable(error.to_string()))?;
        Ok(Self { http, base })
    }

    fn url(&self, segments: &[&str]) -> Result<Url, HubError> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|()| HubError::Unavailable("the Hugging Face address has no path".to_owned()))?
            .pop_if_empty()
            .extend(segments.iter().flat_map(|segment| segment.split('/')));
        Ok(url)
    }

    pub async fn listing(
        &self,
        repository: &Repository,
        revision: &Revision,
        token: Option<&str>,
    ) -> Result<Vec<ModelFile>, HubError> {
        let mut url = self.url(&[
            "api",
            "models",
            repository.as_str(),
            "tree",
            revision.as_str(),
        ])?;
        url.query_pairs_mut().append_pair("recursive", "true");
        let mut request = self.http.get(url).timeout(LISTING_TIMEOUT);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let response = request
            .send()
            .await
            .map_err(|error| HubError::Unavailable(error.to_string()))?;
        let response = answered(response, repository)?;
        let entries: Vec<TreeEntry> = response
            .json()
            .await
            .map_err(|error| HubError::Unavailable(error.to_string()))?;
        Ok(entries
            .into_iter()
            .filter(|entry| entry.kind == "file")
            .map(|entry| ModelFile {
                bytes: entry.lfs.map_or(entry.size, |lfs| lfs.size),
                path: entry.path,
            })
            .collect())
    }

    pub async fn fetch(
        &self,
        repository: &Repository,
        revision: &Revision,
        path: &str,
        token: Option<&str>,
        offset: u64,
    ) -> Result<impl Stream<Item = Result<Bytes, reqwest::Error>> + Unpin + use<>, HubError> {
        let url = self.url(&[repository.as_str(), "resolve", revision.as_str(), path])?;
        let mut request = self.http.get(url);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        if offset > 0 {
            request = request.header(header::RANGE, format!("bytes={offset}-"));
        }
        let response = request
            .send()
            .await
            .map_err(|error| HubError::Unavailable(error.to_string()))?;
        let response = answered(response, repository)?;
        if offset > 0 && response.status() != StatusCode::PARTIAL_CONTENT {
            return Err(HubError::Unavailable(
                "Hugging Face did not resume the file where it stopped".to_owned(),
            ));
        }
        Ok(response.bytes_stream().into_stream().boxed())
    }
}

fn answered(
    response: reqwest::Response,
    repository: &Repository,
) -> Result<reqwest::Response, HubError> {
    match response.status() {
        status if status.is_success() => Ok(response),
        StatusCode::NOT_FOUND => Err(HubError::NotFound(repository.as_str().to_owned())),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(HubError::Refused),
        status => Err(HubError::Unavailable(format!("it answered {status}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_plain_hugging_face_names() {
        assert!(Repository::new("Qwen/Qwen2.5-0.5B-Instruct").is_some());
        assert!(Repository::new("Qwen").is_none());
        assert!(Repository::new("a/b/c").is_none());
        assert!(Repository::new("a/$(reboot)").is_none());
        assert!(Repository::new("../x/y").is_none());
        assert_eq!(
            Revision::new(None).map(|revision| revision.0),
            Some("main".to_owned())
        );
        assert!(Revision::new(Some("v1.0")).is_some());
        assert!(Revision::new(Some("refs/pr/1")).is_none());
    }
}
