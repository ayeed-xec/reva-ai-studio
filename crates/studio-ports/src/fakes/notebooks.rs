use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::sync::Mutex;

use async_trait::async_trait;
use time::OffsetDateTime;

use super::{Faults, lock, opaque_value};
use crate::notebooks::{
    HubToken, HubTokenId, HubUserName, NotebookError, NotebookRuntime, ServerSpec, ServerState,
    StopReason,
};
use crate::value::SecretText;

/// A notebook hub kept in memory. Servers start at once and run until
/// stopped; activity is whatever the test records.
///
/// ```
/// use studio_ports::fakes::InMemoryNotebooks;
/// use studio_ports::notebooks::{HubUserName, NotebookRuntime};
/// use time::OffsetDateTime;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let hub = InMemoryNotebooks::new();
/// let user = HubUserName::new("r23cs0412")?;
/// hub.ensure_user(&user).await?;
/// hub.record_activity(&user, OffsetDateTime::UNIX_EPOCH)?;
/// assert_eq!(hub.last_activity(&user).await?, Some(OffsetDateTime::UNIX_EPOCH));
/// # Ok(())
/// # }
/// ```
pub struct InMemoryNotebooks {
    accounts: Mutex<HashMap<HubUserName, Account>>,
    faults: Faults<NotebookError>,
}

#[derive(Default)]
struct Account {
    server: Option<ServerSpec>,
    tokens: HashSet<HubTokenId>,
    last_activity: Option<OffsetDateTime>,
    stopped_because: Option<StopReason>,
}

impl InMemoryNotebooks {
    /// A hub with no accounts.
    #[must_use]
    pub fn new() -> Self {
        Self {
            accounts: Mutex::new(HashMap::new()),
            faults: Faults::new(),
        }
    }

    /// Stops the person's server as the hub would when their code breaks a limit.
    ///
    /// # Errors
    ///
    /// Returns [`NotebookError::UserNotFound`] when the person has no account.
    pub fn kill(&self, user: &HubUserName, reason: StopReason) -> Result<(), NotebookError> {
        self.with_account(user, |account| {
            account.server = None;
            account.stopped_because = Some(reason);
        })
    }

    /// Records activity on the person's server at `at`.
    ///
    /// # Errors
    ///
    /// Returns [`NotebookError::UserNotFound`] when the hub has no account
    /// for `user`.
    pub fn record_activity(
        &self,
        user: &HubUserName,
        at: OffsetDateTime,
    ) -> Result<(), NotebookError> {
        self.with_account(user, |account| account.last_activity = Some(at))
    }

    /// The spec the person's server is running with, if it is running.
    #[must_use]
    pub fn running_spec(&self, user: &HubUserName) -> Option<ServerSpec> {
        lock(&self.accounts)
            .get(user)
            .and_then(|account| account.server.clone())
    }

    /// Whether `token` is minted for `user` and not yet revoked.
    #[must_use]
    pub fn is_token_live(&self, user: &HubUserName, token: &HubTokenId) -> bool {
        lock(&self.accounts)
            .get(user)
            .is_some_and(|account| account.tokens.contains(token))
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<NotebookError> {
        &self.faults
    }

    fn with_account<T>(
        &self,
        user: &HubUserName,
        change: impl FnOnce(&mut Account) -> T,
    ) -> Result<T, NotebookError> {
        lock(&self.accounts)
            .get_mut(user)
            .map(change)
            .ok_or_else(|| NotebookError::UserNotFound(user.clone()))
    }
}

impl Default for InMemoryNotebooks {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl NotebookRuntime for InMemoryNotebooks {
    async fn ensure_user(&self, user: &HubUserName) -> Result<(), NotebookError> {
        self.faults.admit().await?;
        lock(&self.accounts).entry(user.clone()).or_default();
        Ok(())
    }

    async fn start_server(
        &self,
        user: &HubUserName,
        spec: &ServerSpec,
    ) -> Result<ServerState, NotebookError> {
        self.faults.admit().await?;
        self.with_account(user, |account| {
            account.server.get_or_insert_with(|| spec.clone());
            account.stopped_because = None;
            ServerState::Running
        })
    }

    async fn stop_server(&self, user: &HubUserName) -> Result<(), NotebookError> {
        self.faults.admit().await?;
        self.with_account(user, |account| account.server = None)
    }

    async fn server_state(&self, user: &HubUserName) -> Result<ServerState, NotebookError> {
        self.faults.admit().await?;
        self.with_account(user, |account| {
            if account.server.is_some() {
                ServerState::Running
            } else {
                ServerState::Stopped
            }
        })
    }

    async fn issue_token(
        &self,
        user: &HubUserName,
        _lifetime_seconds: NonZeroU32,
    ) -> Result<HubToken, NotebookError> {
        self.faults.admit().await?;
        let id = HubTokenId::new(opaque_value());
        self.with_account(user, |account| account.tokens.insert(id.clone()))?;
        Ok(HubToken {
            id,
            secret: SecretText::new(opaque_value()),
        })
    }

    async fn revoke_token(
        &self,
        user: &HubUserName,
        token: &HubTokenId,
    ) -> Result<(), NotebookError> {
        self.faults.admit().await?;
        self.with_account(user, |account| {
            account.tokens.remove(token);
        })
    }

    async fn last_activity(
        &self,
        user: &HubUserName,
    ) -> Result<Option<OffsetDateTime>, NotebookError> {
        self.faults.admit().await?;
        self.with_account(user, |account| account.last_activity)
    }

    async fn stop_reason(&self, user: &HubUserName) -> Result<Option<StopReason>, NotebookError> {
        self.faults.admit().await?;
        self.with_account(user, |account| account.stopped_because)
    }
}
