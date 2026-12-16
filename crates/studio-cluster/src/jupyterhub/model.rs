use std::collections::HashMap;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};
use studio_ports::blobs::BlobKey;
use studio_ports::notebooks::{HubUserName, ServerSpec, ServerState};
use time::OffsetDateTime;

const DEFAULT_SERVER: &str = "";
const TOKEN_NOTE: &str = "REVA AI Studio notebook proxy";

#[derive(Deserialize)]
pub(super) struct UserModel {
    servers: HashMap<String, ServerModel>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub(super) last_activity: Option<OffsetDateTime>,
}

#[derive(Deserialize)]
struct ServerModel {
    ready: bool,
    pending: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HubServer {
    Absent,
    Spawning,
    Ready,
    Stopping,
}

impl UserModel {
    pub(super) fn server(&self) -> HubServer {
        let Some(server) = self.servers.get(DEFAULT_SERVER) else {
            return HubServer::Absent;
        };
        match server.pending.as_deref() {
            Some("stop") => HubServer::Stopping,
            Some(_) => HubServer::Spawning,
            None if server.ready => HubServer::Ready,
            None => HubServer::Absent,
        }
    }
}

impl From<HubServer> for ServerState {
    fn from(server: HubServer) -> Self {
        match server {
            HubServer::Absent | HubServer::Stopping => Self::Stopped,
            HubServer::Spawning => Self::Starting,
            HubServer::Ready => Self::Running,
        }
    }
}

#[derive(Serialize)]
pub(super) struct ServerOptions<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    bundle: Option<&'a str>,
    memory_mib: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    gpu_gb: Option<u16>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    datasets: Vec<DatasetOption<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    execution_timeout_seconds: Option<u32>,
}

#[derive(Serialize)]
pub(super) struct DatasetOption<'a> {
    slug: &'a str,
    folder: &'a str,
}

impl<'a> From<&'a ServerSpec> for ServerOptions<'a> {
    fn from(spec: &'a ServerSpec) -> Self {
        Self {
            bundle: spec.bundle.as_ref().map(BlobKey::as_str),
            memory_mib: spec.memory_mib.get(),
            gpu_gb: spec.gpu_gb,
            datasets: spec
                .datasets
                .iter()
                .map(|dataset| DatasetOption {
                    slug: dataset.slug.as_str(),
                    folder: &dataset.folder,
                })
                .collect(),
            execution_timeout_seconds: spec.execution_timeout_seconds.map(NonZeroU32::get),
        }
    }
}

#[derive(Serialize)]
pub(super) struct TokenRequest {
    expires_in: u32,
    note: &'static str,
    scopes: [String; 1],
}

impl TokenRequest {
    pub(super) fn for_server_of(user: &HubUserName, lifetime_seconds: u32) -> Self {
        Self {
            expires_in: lifetime_seconds,
            note: TOKEN_NOTE,
            scopes: [format!("access:servers!server={user}/")],
        }
    }
}

#[derive(Deserialize)]
pub(super) struct IssuedToken {
    pub(super) id: String,
    pub(super) token: String,
}

#[derive(Deserialize)]
pub(super) struct HubMessage {
    pub(super) message: Option<String>,
}
