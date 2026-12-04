use axum::Json;
use axum::extract::State;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use studio_auth::secret::{SecretSource, SecretStamp, SecretString};
use studio_auth::user::UserId;
use studio_observability::langfuse::LangfuseSettings;
use studio_plugin::Caller;
use studio_ports::value::SecretText;
use url::{Host, Url};

use super::connections::{CheckResult, Origin};
use super::store::{self, Saved};
use super::{Settings, SettingsError};

const KEY: &str = "telemetry.langfuse";
const SECRET: &str = "langfuse.secret_key";

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedLangfuse {
    pub enabled: bool,
    pub host: Url,
    pub public_key: String,
    pub sample_rate: f64,
    pub capture_content: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LangfuseForm {
    enabled: bool,
    host: String,
    public_key: String,
    #[serde(default)]
    secret_key: Option<SecretString>,
    sample_rate: f64,
    capture_content: bool,
}

#[derive(Serialize)]
pub(crate) struct LangfuseView {
    enabled: bool,
    host: Option<String>,
    public_key: Option<String>,
    sample_rate: f64,
    capture_content: bool,
    from: Origin,
    saved: Option<Saved>,
    secret_key: SecretCard,
    dropped: u64,
}

#[derive(Serialize)]
struct SecretCard {
    from: Origin,
    set: Option<SecretStamp>,
}

pub async fn saved(
    pool: &sqlx::PgPool,
    secrets: &dyn SecretSource,
) -> Result<Option<(SavedLangfuse, Option<SecretString>)>, SettingsError> {
    match store::saved(pool, KEY).await? {
        Some((value, _)) => Ok(Some((
            serde_json::from_value(value)?,
            secrets.read(SECRET).await?,
        ))),
        None => Ok(None),
    }
}

pub fn effective(saved: SavedLangfuse, secret: SecretText) -> LangfuseSettings {
    LangfuseSettings {
        enabled: saved.enabled,
        host: saved.host,
        public_key: saved.public_key,
        secret_key: secret,
        sample_rate: saved.sample_rate,
        capture_content: saved.capture_content,
    }
}

pub(crate) async fn view(
    State(settings): State<Settings>,
) -> Result<Json<LangfuseView>, SettingsError> {
    Ok(Json(card(&settings).await?))
}

async fn card(settings: &Settings) -> Result<LangfuseView, SettingsError> {
    let saved = store::saved(&settings.pool, KEY).await?;
    let current = settings
        .langfuse
        .as_ref()
        .and_then(|langfuse| langfuse.settings());
    let from = match (&saved, settings.from_file.langfuse) {
        (Some(_), _) => Origin::Studio,
        (None, true) => Origin::File,
        (None, false) => Origin::Missing,
    };
    let stamp = settings.secrets.stamp(SECRET).await?;
    let secret_from = match (&stamp, settings.from_file.langfuse) {
        (Some(_), _) => Origin::Studio,
        (None, true) => Origin::File,
        (None, false) => Origin::Missing,
    };
    let shown: Option<SavedLangfuse> = match &saved {
        Some((value, _)) => Some(serde_json::from_value(value.clone())?),
        None => current.map(|current| SavedLangfuse {
            enabled: current.enabled,
            host: current.host,
            public_key: current.public_key,
            sample_rate: current.sample_rate,
            capture_content: current.capture_content,
        }),
    };
    Ok(LangfuseView {
        enabled: shown.as_ref().is_some_and(|shown| shown.enabled),
        host: shown
            .as_ref()
            .map(|shown| shown.host.as_str().trim_end_matches('/').to_owned()),
        public_key: shown.as_ref().map(|shown| shown.public_key.clone()),
        sample_rate: shown.as_ref().map_or(1.0, |shown| shown.sample_rate),
        capture_content: shown.as_ref().is_none_or(|shown| shown.capture_content),
        from,
        saved: saved.map(|(_, saved)| saved),
        secret_key: SecretCard {
            from: secret_from,
            set: stamp,
        },
        dropped: settings
            .langfuse
            .as_ref()
            .map_or(0, |langfuse| langfuse.dropped()),
    })
}

fn host(text: &str) -> Result<Url, SettingsError> {
    Url::parse(text.trim())
        .ok()
        .filter(|url| match (url.scheme(), url.host()) {
            ("https", Some(_)) => true,
            ("http", Some(Host::Domain(name))) => name == "localhost",
            ("http", Some(Host::Ipv4(address))) => address.is_loopback(),
            ("http", Some(Host::Ipv6(address))) => address.is_loopback(),
            _ => false,
        })
        .ok_or_else(|| {
            SettingsError::Invalid(
                "Enter the full Langfuse address, starting with https://.".to_owned(),
            )
        })
}

pub(crate) async fn save(
    State(settings): State<Settings>,
    caller: Caller,
    Json(form): Json<LangfuseForm>,
) -> Result<Json<LangfuseView>, SettingsError> {
    let host = host(&form.host)?;
    if !(0.0..=1.0).contains(&form.sample_rate) {
        return Err(SettingsError::Invalid(
            "The share of calls to send must be from 0 to 1, such as 0.25 for one call in four."
                .to_owned(),
        ));
    }
    let public_key = form.public_key.trim().to_owned();
    if public_key.is_empty() {
        return Err(SettingsError::Invalid(
            "Paste the project's public key, which starts with pk-lf-.".to_owned(),
        ));
    }
    let pasted = form
        .secret_key
        .filter(|secret| !secret.expose().trim().is_empty());
    let current = settings
        .langfuse
        .as_ref()
        .and_then(|langfuse| langfuse.settings());
    let secret = match (&pasted, &current) {
        (Some(pasted), _) => SecretText::new(pasted.expose().trim()),
        (None, Some(current)) if current.host.origin() == host.origin() => {
            current.secret_key.clone()
        }
        (None, _) => {
            return Err(SettingsError::Invalid(
                "Paste the project's secret key again. A saved key is only sent to the address it was saved with."
                    .to_owned(),
            ));
        }
    };
    let now = settings.clock.now();
    if let Some(pasted) = &pasted {
        let by = UserId::from_uuid(caller.user().as_uuid());
        settings.secrets.write(SECRET, pasted, by, now).await?;
    }
    let saved = SavedLangfuse {
        enabled: form.enabled,
        host,
        public_key,
        sample_rate: form.sample_rate,
        capture_content: form.capture_content,
    };
    store::save(
        &settings.pool,
        KEY,
        &serde_json::to_value(&saved)?,
        caller.user().as_uuid(),
        now,
    )
    .await?;
    if let Some(langfuse) = &settings.langfuse {
        langfuse.reconfigure(Some(effective(saved, secret)));
    }
    Ok(Json(card(&settings).await?))
}

pub(crate) async fn check(
    State(settings): State<Settings>,
) -> Result<Json<CheckResult>, SettingsError> {
    let Some(current) = settings
        .langfuse
        .as_ref()
        .and_then(|langfuse| langfuse.settings())
    else {
        return Err(SettingsError::Invalid(
            "Langfuse is not set up yet. Enter its address and keys and save before checking."
                .to_owned(),
        ));
    };
    let url = format!(
        "{}/api/public/projects",
        current.host.as_str().trim_end_matches('/')
    );
    let host = current.host.host_str().unwrap_or_default().to_owned();
    let answer = settings
        .http
        .get(url)
        .basic_auth(&current.public_key, Some(current.secret_key.expose()))
        .send()
        .await
        .map(|response| response.status());
    let (connected, message) = match answer {
        Ok(status) if status.is_success() => (
            true,
            format!("Connected. Langfuse at {host} accepted the project keys."),
        ),
        Ok(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => (
            false,
            format!(
                "{host} answered but did not accept the keys. Paste the public and secret key of the project again."
            ),
        ),
        Ok(status) => (
            false,
            format!(
                "{host} answered with an error ({}). Check the address, or try again in a few minutes.",
                status.as_u16()
            ),
        ),
        Err(_) => (
            false,
            format!("Could not reach {host}. Check the address and that this server can reach it."),
        ),
    };
    Ok(Json(CheckResult::new(connected, message)))
}
