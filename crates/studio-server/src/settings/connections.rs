use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use studio_auth::secret::{SecretSource, SecretStamp, SecretString};
use studio_auth::user::UserId;
use studio_cluster::kubernetes::ServiceRef;
use studio_plugin::Caller;
use url::{Host, Url};

use super::store::{self, Saved};
use super::{Settings, SettingsError};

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
    waiting_for_restart: bool,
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
    let changed_since_start = saved
        .as_ref()
        .map(|saved| saved.saved_at)
        .into_iter()
        .chain(
            token
                .as_ref()
                .and_then(|token| token.set.as_ref().map(|set| set.set_at)),
        )
        .any(|at| at > settings.started_at);
    Ok(ConnectionCard {
        connection,
        address,
        address_from,
        saved,
        token,
        waiting_for_restart: changed_since_start && connection != Connection::HuggingFace,
    })
}

pub(crate) async fn save(
    State(settings): State<Settings>,
    caller: Caller,
    Path(connection): Path<Connection>,
    Json(form): Json<ConnectionForm>,
) -> Result<Json<ConnectionCard>, SettingsError> {
    let address = connection.address(&form.address)?;
    let now = settings.clock.now();
    let token = form.token.filter(|token| !token.expose().trim().is_empty());
    if connection.token_name().is_some() && token.is_none() {
        let before = effective_address(&settings, connection).await.ok();
        if before.as_deref().and_then(origin) != origin(&address) {
            return Err(SettingsError::Invalid(format!(
                "Paste the token for {} again. A saved token is only sent to the address it was saved with.",
                connection.what()
            )));
        }
    }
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
    Ok(Json(card(&settings, connection).await?))
}

pub(crate) async fn check(
    State(settings): State<Settings>,
    Path(connection): Path<Connection>,
) -> Result<Json<CheckResult>, SettingsError> {
    let address = effective_address(&settings, connection).await?;
    let (url, token) = if connection == Connection::Alertmanager {
        let cluster = effective_address(&settings, Connection::Cluster).await?;
        let service: ServiceRef = address
            .parse()
            .map_err(|_| SettingsError::Invalid(format!("{address} is not a service.")))?;
        let root = format!(
            "{cluster}/k8s/clusters/{}",
            settings.from_file.rancher_cluster
        );
        (
            format!("{}{}", service.proxy_url(&root), connection.check_path()),
            effective_token(&settings, Connection::Cluster).await?,
        )
    } else {
        (
            format!("{address}/{}", connection.check_path()),
            effective_token(&settings, connection).await?,
        )
    };
    Ok(Json(
        probe(&settings.http, connection, &url, token.as_ref()).await,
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
