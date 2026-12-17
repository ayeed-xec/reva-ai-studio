//! Per-person notebook servers run by `JupyterHub`.

use std::num::NonZeroU32;

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;

use crate::blobs::BlobKey;
use crate::datasets::MountedDataset;
use crate::value::{InvalidValue, SecretText, text_value};

/// Starts, stops and watches one notebook server per person, and mints the
/// hub tokens the notebook proxy adds on the server side.
///
/// Starting a running server, stopping a stopped one and revoking a revoked
/// token all succeed, so callers can retry freely.
///
/// ```
/// use studio_ports::fakes::InMemoryNotebooks;
/// use studio_ports::notebooks::{HubUserName, NotebookRuntime, ServerSpec, ServerState};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let hub = InMemoryNotebooks::new();
/// let user = HubUserName::new("r23cs0412")?;
/// hub.ensure_user(&user).await?;
/// let spec = ServerSpec { bundle: None, memory_mib: 1024.try_into()?, gpu_gb: None, datasets: Vec::new(), execution_timeout_seconds: None };
/// assert_eq!(hub.start_server(&user, &spec).await?, ServerState::Running);
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait NotebookRuntime: Send + Sync {
    /// Creates the hub account for `user` if it does not exist.
    async fn ensure_user(&self, user: &HubUserName) -> Result<(), NotebookError>;

    /// Starts the person's server with `spec`, or reports the running one.
    async fn start_server(
        &self,
        user: &HubUserName,
        spec: &ServerSpec,
    ) -> Result<ServerState, NotebookError>;

    /// Stops the person's server, keeping the home folder.
    async fn stop_server(&self, user: &HubUserName) -> Result<(), NotebookError>;

    /// Reports whether the person's server is stopped, starting or running.
    async fn server_state(&self, user: &HubUserName) -> Result<ServerState, NotebookError>;

    /// Mints a hub token for `user` that expires after `lifetime_seconds`.
    async fn issue_token(
        &self,
        user: &HubUserName,
        lifetime_seconds: NonZeroU32,
    ) -> Result<HubToken, NotebookError>;

    /// Revokes a token minted by [`NotebookRuntime::issue_token`].
    async fn revoke_token(
        &self,
        user: &HubUserName,
        token: &HubTokenId,
    ) -> Result<(), NotebookError>;

    /// The last time the hub saw activity on the person's server, if ever.
    async fn last_activity(
        &self,
        user: &HubUserName,
    ) -> Result<Option<OffsetDateTime>, NotebookError>;

    /// Why the hub last stopped the person's server on its own, if it did.
    /// Hubs that do not report kills answer `None`.
    async fn stop_reason(&self, _user: &HubUserName) -> Result<Option<StopReason>, NotebookError> {
        Ok(None)
    }
}

/// Why the hub stopped a server without being asked.
///
/// ```
/// use studio_ports::notebooks::StopReason;
///
/// assert_ne!(StopReason::OutOfMemory, StopReason::TimedOut);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopReason {
    /// The person's code used more memory than the server's limit.
    OutOfMemory,
    /// A cell ran past the execution limit.
    TimedOut,
}

/// A `JupyterHub` user name: 1 to 64 lowercase letters, digits, `-`, `_` or
/// `.`, starting with a letter or digit. It appears in the proxied path
/// `/jupyter/user/<name>/`, so nothing that could change the path is allowed.
///
/// ```
/// use studio_ports::notebooks::HubUserName;
///
/// assert!(HubUserName::new("r23cs0412").is_ok());
/// assert!(HubUserName::new("../admin").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HubUserName(String);

impl HubUserName {
    /// Accepts a name that is safe to place in a URL path segment.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] when `value` breaks the rules above.
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        let allowed = |byte: u8| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.')
        };
        let starts_well = value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
        if starts_well && value.len() <= 64 && value.bytes().all(allowed) {
            Ok(Self(value))
        } else {
            Err(InvalidValue::new(
                "notebook user name",
                value,
                "it must be 1 to 64 lowercase letters, digits, '-', '_' or '.', starting with a letter or digit",
            ))
        }
    }
}

text_value!(HubUserName);

/// What a notebook server is started with.
///
/// ```
/// use studio_ports::blobs::BlobKey;
/// use studio_ports::notebooks::ServerSpec;
///
/// let spec = ServerSpec {
///     bundle: Some(BlobKey::new("labs/transformers-101/v2/bundle.zip")?),
///     memory_mib: 2048.try_into()?,
///     gpu_gb: None,
///     datasets: Vec::new(),
///     execution_timeout_seconds: None,
/// };
/// assert_eq!(spec.memory_mib.get(), 2048);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerSpec {
    /// The lab bundle to mount, if the server is opened for a lab.
    pub bundle: Option<BlobKey>,
    /// The memory limit of the server's container.
    pub memory_mib: NonZeroU32,
    /// The GPU share to attach, in gigabytes of GPU memory, if the student chose one.
    pub gpu_gb: Option<u16>,
    /// The library datasets to mount read-only under `~/datasets/`.
    pub datasets: Vec<MountedDataset>,
    /// How long one cell may run before the server stops it, if limited.
    pub execution_timeout_seconds: Option<NonZeroU32>,
}

/// Where a notebook server is in its life.
///
/// ```
/// use studio_ports::notebooks::ServerState;
///
/// assert_ne!(ServerState::Starting, ServerState::Running);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerState {
    /// No server is running; the home folder is kept.
    Stopped,
    /// The hub is starting the server.
    Starting,
    /// The server is ready to proxy to.
    Running,
}

/// A hub API token for one person.
///
/// ```
/// use studio_ports::notebooks::{HubToken, HubTokenId};
/// use studio_ports::value::SecretText;
///
/// let token = HubToken { id: HubTokenId::new("a17"), secret: SecretText::new("hidden") };
/// assert_eq!(token.id.as_str(), "a17");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubToken {
    /// The hub's id for the token, used to revoke it.
    pub id: HubTokenId,
    /// The token itself, added to proxied requests and never sent to a browser.
    pub secret: SecretText,
}

/// The hub's id for a token.
///
/// ```
/// use studio_ports::notebooks::HubTokenId;
///
/// assert_eq!(HubTokenId::new("a17").to_string(), "a17");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HubTokenId(String);

impl HubTokenId {
    /// Wraps an id returned by the hub.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
}

text_value!(HubTokenId);

/// Why a notebook operation failed.
///
/// ```
/// use studio_ports::notebooks::{HubUserName, NotebookError};
///
/// let error = NotebookError::UserNotFound(HubUserName::new("r23cs0412")?);
/// assert!(error.to_string().contains("r23cs0412"));
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NotebookError {
    /// The hub could not be reached or answered with a server error.
    #[error(
        "the notebook service could not be reached ({0}); labs stay open for reading meanwhile"
    )]
    Unavailable(String),
    /// The hub has no account for this person.
    #[error("there is no notebook account for `{0}`; open a lab once to create it")]
    UserNotFound(HubUserName),
    /// The hub could not start the server.
    #[error(
        "the notebook server did not start ({0}); ask the lab's faculty to check its memory setting"
    )]
    StartFailed(String),
}
