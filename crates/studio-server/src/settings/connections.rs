use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use studio_auth::secret::{SecretSource, SecretStamp, SecretString};
use studio_auth::user::UserId;
use studio_cluster::kubernetes::ServiceRef;
use studio_db::audit::{AuditId, NewAuditEvent};
use studio_plugin::Caller;
use time::OffsetDateTime;
use url::{Host, Url};

use super::store::{self, Saved};
use super::{ID, Reconnect, Settings, SettingsError, overlay};
use crate::adapters::{self, Fresh};
use crate::config::Config;
use crate::router::REQUEST_ID;

const SWAP: &str = "SWAP";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    Cluster,
    StudentRouter,
    ResearcherRouter,
    Prometheus,
    Alertmanager,
    HuggingFace,
}

pub struct SavedConnection {
    pub address: String,
    pub token: Option<SecretString>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConnectionForm {
    address: String,
    #[serde(default)]
    token: Option<SecretString>,
}

#[derive(Serialize, Deserialize)]
struct SavedAddress {
    address: String,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Origin {
    File,
    Studio,
    Missing,
}

#[derive(Serialize)]
pub(crate) struct ConnectionsView {
    cards: Vec<ConnectionCard>,
}

#[derive(Serialize)]
pub(crate) struct ConnectionCard {
    connection: Connection,
    address: Option<String>,
    address_from: Origin,
    saved: Option<Saved>,
    token: Option<TokenCard>,
}

#[derive(Serialize)]
struct TokenCard {
    from: Origin,
    set: Option<SecretStamp>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CheckResult {
    connected: bool,
    message: String,
}

impl CheckResult {
    pub(crate) fn new(connected: bool, message: String) -> Self {
        Self { connected, message }
    }
}

impl Connection {
    const ALL: [Self; 6] = [
        Self::Cluster,
        Self::StudentRouter,
        Self::ResearcherRouter,
        Self::Prometheus,
        Self::Alertmanager,
        Self::HuggingFace,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Cluster => "cluster",
            Self::StudentRouter => "router.student",
            Self::ResearcherRouter => "router.researcher",
            Self::Prometheus => "prometheus",
            Self::Alertmanager => "alertmanager",
            Self::HuggingFace => "huggingface",
        }
    }

    fn token_name(self) -> Option<&'static str> {
        match self {
            Self::Cluster => Some("cluster.token"),
            Self::StudentRouter => Some("router.student.token"),
            Self::ResearcherRouter => Some("router.researcher.token"),
            Self::Prometheus => Some("prometheus.token"),
            Self::Alertmanager => None,
            Self::HuggingFace => Some("huggingface.token"),
        }
    }

    fn check_path(self) -> &'static str {
        match self {
            Self::Cluster => "v3",
            Self::StudentRouter | Self::ResearcherRouter => "models",
            Self::Prometheus => "api/v1/status/buildinfo",
            Self::Alertmanager => "api/v2/status",
            Self::HuggingFace => "api/whoami-v2",
        }
    }

    fn what(self) -> &'static str {
        match self {
            Self::Cluster => "the Rancher server",
            Self::StudentRouter => "the class model router",
            Self::ResearcherRouter => "the researcher model router",
            Self::Prometheus => "Prometheus",
            Self::Alertmanager => "Alertmanager",
            Self::HuggingFace => "Hugging Face",
        }
    }

    fn address(self, text: &str) -> Result<String, SettingsError> {
        let text = text.trim();
        if self == Self::Alertmanager {
            return text.parse::<ServiceRef>().map(|service| service.address()).map_err(|_| {
                SettingsError::Invalid(
                    "Write the alert service as namespace/service:port, such as cattle-monitoring-system/alertmanager:9093.".to_owned(),
                )
            });
        }
        Url::parse(text)
            .ok()
            .filter(|url| match (url.scheme(), url.host()) {
                ("https", Some(_)) => true,
                ("http", Some(Host::Domain(name))) => name == "localhost",
                ("http", Some(Host::Ipv4(address))) => address.is_loopback(),
                ("http", Some(Host::Ipv6(address))) => address.is_loopback(),
                _ => false,
            })
            .map(|url| url.as_str().trim_end_matches('/').to_owned())
            .ok_or_else(|| {
                SettingsError::Invalid("Enter the full address, starting with https://.".to_owned())
            })
    }
}

pub async fn saved(
    pool: &sqlx::PgPool,
    secrets: &dyn SecretSource,
) -> Result<BTreeMap<Connection, SavedConnection>, SettingsError> {
    let mut found = BTreeMap::new();
    for connection in Connection::ALL {
        if let Some((value, _)) = store::saved(pool, connection.key()).await? {
            let SavedAddress { address } = serde_json::from_value(value)?;
            let token = match connection.token_name() {
                Some(name) => secrets.read(name).await?,
                None => None,
            };
            found.insert(connection, SavedConnection { address, token });
        }
    }
    Ok(found)
}

pub(crate) async fn list(
    State(settings): State<Settings>,
) -> Result<Json<ConnectionsView>, SettingsError> {
    let mut cards = Vec::with_capacity(Connection::ALL.len());
    for connection in Connection::ALL {
        cards.push(card(&settings, connection).await?);
    }
    Ok(Json(ConnectionsView { cards }))
}

async fn card(
    settings: &Settings,
    connection: Connection,
) -> Result<ConnectionCard, SettingsError> {
    let file = settings.from_file.connections.get(&connection);
    let saved = store::saved(&settings.pool, connection.key()).await?;
    let (address, address_from, saved) = match (saved, file) {
        (Some((value, saved)), _) => {
            let SavedAddress { address } = serde_json::from_value(value)?;
            (Some(address), Origin::Studio, Some(saved))
        }
        (None, Some(file)) => (Some(file.address.clone()), Origin::File, None),
        (None, None) => (None, Origin::Missing, None),
    };
    let token = match connection.token_name() {
        Some(name) => {
            let set = settings.secrets.stamp(name).await?;
            let from = match (&set, file.and_then(|file| file.token_file.as_ref())) {
                (Some(_), _) => Origin::Studio,
                (None, Some(_)) => Origin::File,
                (None, None) => Origin::Missing,
            };
            Some(TokenCard { from, set })
        }
        None => None,
    };
    Ok(ConnectionCard {
        connection,
        address,
        address_from,
        saved,
        token,
    })
}

pub(crate) async fn save(
    State(settings): State<Settings>,
    caller: Caller,
    headers: HeaderMap,
    Path(connection): Path<Connection>,
    Json(form): Json<ConnectionForm>,
) -> Result<Json<ConnectionCard>, SettingsError> {
    let address = connection.address(&form.address)?;
    let token = form.token.filter(|token| !token.expose().trim().is_empty());
    let _one_save_at_a_time = settings.saving.lock().await;
    if connection.token_name().is_some() && token.is_none() {
        let before = effective_address(&settings, connection).await.ok();
        if before.as_deref().and_then(origin) != origin(&address) {
            return Err(SettingsError::Invalid(format!(
                "Paste the token for {} again. A saved token is only sent to the address it was saved with.",
                connection.what()
            )));
        }
    }
    let sent = match &token {
        Some(token) => Some(copy(token)),
        None => effective_token(&settings, connection).await?,
    };
    let (url, sent) = target(&settings, connection, &address, sent).await?;
    let answer = probe(&settings.http, connection, &url, sent.as_ref()).await;
    if !answer.connected {
        return Err(SettingsError::Invalid(format!(
            "{} Nothing was saved; the studio keeps using the connection it had.",
            answer.message
        )));
    }
    let fresh = fresh(
        &settings,
        connection,
        SavedConnection {
            address: address.clone(),
            token: token.as_ref().map(copy),
        },
    )
    .await?;
    let now = settings.clock.now();
    if let (Some(name), Some(token)) = (connection.token_name(), &token) {
        let by = UserId::from_uuid(caller.user().as_uuid());
        settings.secrets.write(name, token, by, now).await?;
    }
    store::save(
        &settings.pool,
        connection.key(),
        &serde_json::to_value(SavedAddress { address })?,
        caller.user().as_uuid(),
        now,
    )
    .await?;
    if let Some((reconnect, fresh)) = fresh {
        fresh.swap_into(&reconnect.clients);
        tracing::info!(
            ?connection,
            "a connection saved in the studio is now in use"
        );
        record_swap(&settings, &caller, &headers, connection, now).await;
    }
    Ok(Json(card(&settings, connection).await?))
}

fn copy(token: &SecretString) -> SecretString {
    SecretString::new(token.expose())
}

async fn fresh(
    settings: &Settings,
    connection: Connection,
    pending: SavedConnection,
) -> Result<Option<(Arc<Reconnect>, Fresh)>, SettingsError> {
    let Some(reconnect) = &settings.reconnect else {
        return Ok(None);
    };
    let unusable = |error: &dyn std::error::Error| SettingsError::NotUsable(error.to_string());
    let mut config = Config::load(&reconnect.config_path).map_err(|error| unusable(&error))?;
    let mut all = saved(&settings.pool, settings.secrets.as_ref()).await?;
    let token = pending
        .token
        .or_else(|| all.remove(&connection).and_then(|before| before.token));
    all.insert(
        connection,
        SavedConnection {
            address: pending.address,
            token,
        },
    );
    overlay(&mut config, all);
    let fresh = adapters::fresh(
        &mut config,
        &reconnect.clients,
        &settings.pool,
        Arc::clone(&settings.secrets),
    )
    .map_err(|error| unusable(&error))?;
    Ok(Some((Arc::clone(reconnect), fresh)))
}

async fn record_swap(
    settings: &Settings,
    caller: &Caller,
    headers: &HeaderMap,
    connection: Connection,
    at: OffsetDateTime,
) {
    let id = AuditId::generate();
    let path = format!("/api/settings/connections/{}/in-use", connection.key());
    let event = NewAuditEvent {
        id,
        request_id: headers
            .get(REQUEST_ID)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default(),
        actor: Some(caller.user().as_uuid()),
        method: SWAP,
        path: &path,
        plugin: Some(ID),
        at,
    };
    let recorded = match studio_db::store::begin_audit(&settings.pool, &event).await {
        Ok(()) => studio_db::store::finish_audit(&settings.pool, id, 200, at).await,
        Err(error) => Err(error),
    };
    if let Err(error) = recorded {
        tracing::error!(%error, %path, "the switch to a saved connection could not be recorded");
    }
}

pub(crate) async fn check(
    State(settings): State<Settings>,
    Path(connection): Path<Connection>,
) -> Result<Json<CheckResult>, SettingsError> {
    let address = effective_address(&settings, connection).await?;
    let token = effective_token(&settings, connection).await?;
    let (url, token) = target(&settings, connection, &address, token).await?;
    Ok(Json(
        probe(&settings.http, connection, &url, token.as_ref()).await,
    ))
}

async fn target(
    settings: &Settings,
    connection: Connection,
    address: &str,
    token: Option<SecretString>,
) -> Result<(String, Option<SecretString>), SettingsError> {
    if connection != Connection::Alertmanager {
        return Ok((format!("{address}/{}", connection.check_path()), token));
    }
    let cluster = effective_address(settings, Connection::Cluster).await?;
    let service: ServiceRef = address
        .parse()
        .map_err(|_| SettingsError::Invalid(format!("{address} is not a service.")))?;
    let root = format!(
        "{cluster}/k8s/clusters/{}",
        settings.from_file.rancher_cluster
    );
    Ok((
        format!("{}{}", service.proxy_url(&root), connection.check_path()),
        effective_token(settings, Connection::Cluster).await?,
    ))
}

fn origin(address: &str) -> Option<url::Origin> {
    Url::parse(address).ok().map(|url| url.origin())
}

async fn effective_address(
    settings: &Settings,
    connection: Connection,
) -> Result<String, SettingsError> {
    if let Some((value, _)) = store::saved(&settings.pool, connection.key()).await? {
        let SavedAddress { address } = serde_json::from_value(value)?;
        return Ok(address);
    }
    settings
        .from_file
        .connections
        .get(&connection)
        .map(|file| file.address.trim_end_matches('/').to_owned())
        .ok_or_else(|| {
            SettingsError::Invalid(format!(
                "No address is set for {} yet. Enter it and save before checking.",
                connection.what()
            ))
        })
}

async fn effective_token(
    settings: &Settings,
    connection: Connection,
) -> Result<Option<SecretString>, SettingsError> {
    let Some(name) = connection.token_name() else {
        return Ok(None);
    };
    if let Some(token) = settings.secrets.read(name).await? {
        return Ok(Some(token));
    }
    match settings
        .from_file
        .connections
        .get(&connection)
        .and_then(|file| file.token_file.as_ref())
    {
        Some(path) => SecretString::from_file(path)
            .map(Some)
            .map_err(|error| SettingsError::Invalid(format!("{error}."))),
        None => Err(SettingsError::Invalid(format!(
            "No token is set for {} yet. Paste it and save before checking.",
            connection.what()
        ))),
    }
}

pub(crate) async fn probe(
    http: &reqwest::Client,
    connection: Connection,
    url: &str,
    token: Option<&SecretString>,
) -> CheckResult {
    let host = Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| url.to_owned());
    let what = connection.what();
    let request = token.into_iter().fold(http.get(url), |request, token| {
        request.bearer_auth(token.expose())
    });
    let (connected, message) = match request.send().await.map(|response| response.status()) {
        Ok(status) if status.is_success() => {
            (true, format!("Connected. {what} at {host} answered."))
        }
        Ok(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => (
            false,
            format!(
                "{host} answered but did not accept the token. Paste a fresh token and save, then check again."
            ),
        ),
        Ok(StatusCode::NOT_FOUND) => (
            false,
            format!("{host} answered, but not as {what} would. Check the address."),
        ),
        Ok(status) => (
            false,
            format!(
                "{host} answered with an error ({}). Check the address, or try again in a few minutes.",
                status.as_u16()
            ),
        ),
        Err(error) if error.is_timeout() => (
            false,
            format!(
                "{host} did not answer within 10 seconds. Check the address and that this server can reach it."
            ),
        ),
        Err(_) => (
            false,
            format!("Could not reach {host}. Check the address and that this server can reach it."),
        ),
    };
    CheckResult { connected, message }
}
