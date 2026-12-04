use axum::http::header::AUTHORIZATION;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::json;
use studio_ports::notebooks::HubUserName;
use url::Url;

use crate::error::NotebookError;
use crate::hub::Hub;
use crate::proxy::authorization;

#[derive(Deserialize)]
struct FileModel {
    content: Option<String>,
}

fn upstream(error: impl std::fmt::Display) -> NotebookError {
    NotebookError::Upstream(error.to_string())
}

fn contents_address(hub: &Hub, user: &HubUserName, path: &str) -> Result<Url, NotebookError> {
    let mut address = hub
        .base
        .join(&format!("user/{user}/api/contents/"))
        .map_err(upstream)?;
    address
        .path_segments_mut()
        .map_err(|()| upstream("the notebook address cannot hold a file path"))?
        .pop_if_empty()
        .extend(path.split('/'));
    Ok(address)
}

pub(crate) async fn read(
    hub: &Hub,
    user: &HubUserName,
    path: &str,
) -> Result<Option<String>, NotebookError> {
    let mut address = contents_address(hub, user, path)?;
    address
        .query_pairs_mut()
        .append_pair("type", "file")
        .append_pair("format", "text")
        .append_pair("content", "1");
    let secret = hub.secret(user).await?;
    let answer = hub
        .http
        .get(address)
        .header(AUTHORIZATION, authorization(&secret)?)
        .send()
        .await
        .map_err(upstream)?;
    if answer.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let model: FileModel = answer
        .error_for_status()
        .map_err(upstream)?
        .json()
        .await
        .map_err(upstream)?;
    Ok(model.content)
}

pub(crate) async fn write(
    hub: &Hub,
    user: &HubUserName,
    path: &str,
    text: &str,
) -> Result<(), NotebookError> {
    let address = contents_address(hub, user, path)?;
    let secret = hub.secret(user).await?;
    hub.http
        .put(address)
        .header(AUTHORIZATION, authorization(&secret)?)
        .json(&json!({ "type": "file", "format": "text", "content": text }))
        .send()
        .await
        .map_err(upstream)?
        .error_for_status()
        .map_err(upstream)?;
    Ok(())
}

async fn put(
    hub: &Hub,
    user: &HubUserName,
    path: &str,
    model: serde_json::Value,
) -> Result<(), NotebookError> {
    let address = contents_address(hub, user, path)?;
    let secret = hub.secret(user).await?;
    hub.http
        .put(address)
        .header(AUTHORIZATION, authorization(&secret)?)
        .json(&model)
        .send()
        .await
        .map_err(upstream)?
        .error_for_status()
        .map_err(upstream)?;
    Ok(())
}

pub(crate) async fn make_folder(
    hub: &Hub,
    user: &HubUserName,
    path: &str,
) -> Result<(), NotebookError> {
    put(hub, user, path, json!({ "type": "directory" })).await
}

pub(crate) async fn write_bytes(
    hub: &Hub,
    user: &HubUserName,
    path: &str,
    bytes: &[u8],
) -> Result<(), NotebookError> {
    put(
        hub,
        user,
        path,
        json!({ "type": "file", "format": "base64", "content": STANDARD.encode(bytes) }),
    )
    .await
}
