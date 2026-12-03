use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use axum::http::{Method, StatusCode};
use serde_json::json;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use studio_auth::config::IdentityConfig;
use studio_auth::http::{LOCAL_SIGN_IN_PATH, SIGN_OUT_PATH};
use studio_messaging::config::MessagingConfig;
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::identity::EmailAddress;
use studio_ports::notifier::{ChannelName, Notification, Recipient};
use studio_server::adapters::Ports;
use studio_server::config::{BlobsConfig, InferenceConfig, MetricsConfig};
use studio_server::{identity, registry};
use tracing::Level;
use url::Url;
use uuid::Uuid;

use crate::support::{TestResult, host};

const CLUSTER_TOKEN: &str = "fixture-cluster-token-3c1f9a";
const WEBHOOK_SIGNATURE: &str = "fixture-teams-signature-77d2";
const SMTP_PASSWORD: &str = "fixture-smtp-password-b41e";
const ADMIN_PASSWORD: &str = "fixture admin password 5e2c";
const MISTYPED_PASSWORD: &str = "fixture mistyped password 91ad";

#[derive(Clone, Default)]
struct CapturedLog(Arc<Mutex<Vec<u8>>>);

impl CapturedLog {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(PoisonError::into_inner)).into_owned()
    }
}

impl Write for CapturedLog {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn secret_file(contents: &str) -> io::Result<PathBuf> {
    let path = std::env::temp_dir().join(format!("studio-secret-{}", Uuid::new_v4()));
    fs::write(&path, contents)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

fn configured_ports() -> Result<Ports, Box<dyn std::error::Error>> {
    let metrics: MetricsConfig = toml::from_str(&format!(
        "adapter = \"prometheus\"\nendpoint = \"http://127.0.0.1:9/prometheus\"\ntoken_file = \"{}\"\n",
        secret_file(&format!("{CLUSTER_TOKEN}\n"))?.display()
    ))?;
    let notifications: MessagingConfig = toml::from_str(&format!(
        r#"
[smtp]
host = "127.0.0.1"
port = 9
security = "tls"
sender = "REVA AI Studio <ai-studio@example.org>"
credentials = {{ username = "ai-studio", password_file = "{}" }}

[[teams]]
channel = "gpu-operations"
webhook_file = "{}"
"#,
        secret_file(SMTP_PASSWORD)?.display(),
        secret_file(&format!(
            "https://127.0.0.1:9/webhookb2/{WEBHOOK_SIGNATURE}"
        ))?
        .display()
    ))?;
    Ok(Ports::from_config(
        Some(&InferenceConfig::Fake),
        Some(&metrics),
        &BlobsConfig::Fake,
        &notifications,
        &PgPoolOptions::new().connect_lazy_with(PgConnectOptions::new()),
    )?)
}

fn first_admin() -> Result<IdentityConfig, Box<dyn std::error::Error>> {
    Ok(toml::from_str(&format!(
        r#"
adapter = "local"

[[accounts]]
username = "lab.admin"
display_name = "AI Lab Administrator"
persona = "admin"
password_file = "{}"
"#,
        secret_file(ADMIN_PASSWORD)?.display()
    ))?)
}

#[tokio::test]
async fn no_configured_secret_reaches_the_log_at_debug_level() -> TestResult {
    let log = CapturedLog::default();
    let writer = log.clone();
    tracing::subscriber::set_global_default(
        tracing_subscriber::fmt()
            .json()
            .with_current_span(true)
            .with_max_level(Level::DEBUG)
            .with_writer(move || writer.clone())
            .finish(),
    )?;
    let ports = configured_ports()?;
    let gpus = vec![GpuDevice::whole(NodeName::new("gpu-node-a")?, 0)];
    let host = host(registry::compiled_in(&ports, gpus)?).await?;
    identity::sign_in(
        first_admin()?,
        &Url::parse("https://studio.example.org")?,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await?;

    let mistyped = host
        .send(
            Method::POST,
            LOCAL_SIGN_IN_PATH,
            None,
            Some(&json!({ "username": "lab.admin", "password": MISTYPED_PASSWORD })),
        )
        .await?;
    assert_eq!(mistyped.status, StatusCode::UNAUTHORIZED);
    let signed_in = host
        .send(
            Method::POST,
            LOCAL_SIGN_IN_PATH,
            None,
            Some(&json!({ "username": "lab.admin", "password": ADMIN_PASSWORD })),
        )
        .await?;
    let cookie = signed_in
        .headers
        .get(axum::http::header::SET_COOKIE)
        .ok_or("signing in set no cookie")?
        .to_str()?
        .split(';')
        .next()
        .ok_or("the session cookie is empty")?
        .to_owned();
    for path in [
        "/api/monitoring/gpus",
        "/api/monitoring/serving",
        "/api/monitoring/history",
    ] {
        host.send_as(&cookie, Method::GET, path, None).await?;
    }
    let mut failures = Vec::new();
    for recipient in [
        Recipient::Channel(ChannelName::new("gpu-operations")?),
        Recipient::Email(EmailAddress::new("fixture.faculty@example.org")?),
    ] {
        let sent = ports
            .notifier
            .send(&Notification {
                recipient,
                subject: "Drift on worker-1".to_owned(),
                body: "A pod runs without a booking.".to_owned(),
            })
            .await;
        failures.push(format!("{sent:?}"));
    }
    host.send_as(&cookie, Method::POST, SIGN_OUT_PATH, None)
        .await?;

    let logged = log.text();
    assert!(logged.contains("\"level\":\"DEBUG\""), "{logged}");
    assert!(logged.contains("/api/monitoring/gpus"), "{logged}");
    let session = cookie
        .split_once('=')
        .map(|(_, value)| value)
        .ok_or("the session cookie has no value")?;
    for secret in [
        CLUSTER_TOKEN,
        WEBHOOK_SIGNATURE,
        SMTP_PASSWORD,
        ADMIN_PASSWORD,
        MISTYPED_PASSWORD,
        session,
    ] {
        assert!(!logged.contains(secret), "the log holds {secret}");
        for failure in &failures {
            assert!(!failure.contains(secret), "{failure} holds {secret}");
        }
    }
    Ok(())
}
