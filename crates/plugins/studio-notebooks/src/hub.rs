use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reqwest::redirect::Policy;
use studio_plugin::UserId;
use studio_ports::notebooks::{
    HubToken, HubUserName, NotebookError as HubError, NotebookRuntime, ServerSpec, ServerState,
    StopReason,
};
use studio_ports::value::{InvalidValue, SecretText};
use tokio::time::Instant;
use url::Url;

const TOKEN_LIFETIME_SECONDS: NonZeroU32 = NonZeroU32::MIN.saturating_add(3599);
const RENEW_AFTER: Duration = Duration::from_secs(50 * 60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

pub struct HubConnection {
    pub runtime: Arc<dyn NotebookRuntime>,
    pub url: Url,
    pub origin: Url,
}

pub(crate) struct Hub {
    runtime: Arc<dyn NotebookRuntime>,
    pub(crate) base: Url,
    pub(crate) origin: Url,
    pub(crate) http: reqwest::Client,
    leases: Mutex<HashMap<HubUserName, Lease>>,
}

struct Lease {
    token: HubToken,
    renew_at: Instant,
}

pub(crate) fn hub_name(user: UserId) -> Result<HubUserName, InvalidValue> {
    HubUserName::new(user.as_uuid().to_string())
}

impl Hub {
    pub(crate) fn new(connection: HubConnection) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .redirect(Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()?;
        Ok(Self {
            runtime: connection.runtime,
            base: connection.url,
            origin: connection.origin,
            http,
            leases: Mutex::new(HashMap::new()),
        })
    }

    pub(crate) fn serves(&self, host: Option<&str>) -> bool {
        let own = match (self.origin.host_str(), self.origin.port()) {
            (Some(name), Some(port)) => format!("{name}:{port}"),
            (Some(name), None) => name.to_owned(),
            (None, _) => return false,
        };
        host.is_some_and(|host| host.eq_ignore_ascii_case(&own))
    }

    pub(crate) async fn start(
        &self,
        user: &HubUserName,
        spec: &ServerSpec,
    ) -> Result<ServerState, HubError> {
        self.runtime.ensure_user(user).await?;
        self.runtime.start_server(user, spec).await
    }

    pub(crate) async fn state(&self, user: &HubUserName) -> Result<ServerState, HubError> {
        match self.runtime.server_state(user).await {
            Err(HubError::UserNotFound(_)) => Ok(ServerState::Stopped),
            state => state,
        }
    }

    pub(crate) async fn stop(&self, user: &HubUserName) -> Result<(), HubError> {
        let lease = self.leases().remove(user);
        if let Some(lease) = lease {
            self.runtime.revoke_token(user, &lease.token.id).await?;
        }
        match self.runtime.stop_server(user).await {
            Err(HubError::UserNotFound(_)) => Ok(()),
            stopped => stopped,
        }
    }

    pub(crate) async fn stop_reason(
        &self,
        user: &HubUserName,
    ) -> Result<Option<StopReason>, HubError> {
        match self.runtime.stop_reason(user).await {
            Err(HubError::UserNotFound(_)) => Ok(None),
            reason => reason,
        }
    }

    pub(crate) async fn secret(&self, user: &HubUserName) -> Result<SecretText, HubError> {
        let current = self
            .leases()
            .get(user)
            .filter(|lease| lease.renew_at > Instant::now())
            .map(|lease| lease.token.secret.clone());
        if let Some(secret) = current {
            return Ok(secret);
        }
        let token = self
            .runtime
            .issue_token(user, TOKEN_LIFETIME_SECONDS)
            .await?;
        let secret = token.secret.clone();
        let replaced = self.leases().insert(
            user.clone(),
            Lease {
                token,
                renew_at: Instant::now() + RENEW_AFTER,
            },
        );
        if let Some(old) = replaced
            && let Err(error) = self.runtime.revoke_token(user, &old.token.id).await
        {
            tracing::warn!(%error, %user, "a replaced notebook token could not be revoked; it expires on its own");
        }
        Ok(secret)
    }

    fn leases(&self) -> std::sync::MutexGuard<'_, HashMap<HubUserName, Lease>> {
        self.leases.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
