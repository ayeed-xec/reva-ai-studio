use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Json;
use axum::Router;
use axum::http::{Method, StatusCode};
use axum::routing::get;
use serde_json::{Value, json};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use studio_admin::Admin;
use studio_auth::persona::Persona;
use studio_messaging::config::MessagingConfig;
use studio_plugin::Plugin;
use studio_server::adapters::Ports;
use studio_server::config::{BlobsConfig, InferenceConfig, MetricsConfig};
use studio_server::settings::{FromFile, Reconnect};
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

use crate::support::{Answer, Host, TestResult, host_with_settings};

const TOKEN: &str = "fixture-live-router-token-do-not-show";
const SAVE: &str = "/api/settings/connections/student_router";

struct Mock {
    address: String,
    asked: Arc<AtomicUsize>,
}

async fn router(model: &'static str) -> Result<Mock, Box<dyn Error>> {
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&asked);
    let app = Router::new().route(
        "/student/v1/models",
        get(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            async move { Json(json!({ "data": [{ "id": model }] })) }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = format!(
        "http://127.0.0.1:{}/student/v1",
        listener.local_addr()?.port()
    );
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(Mock { address, asked })
}

fn private_file(name: &str, contents: &str) -> Result<PathBuf, Box<dyn Error>> {
    let path = std::env::temp_dir().join(format!("{name}-{}", Uuid::new_v4()));
    fs::write(&path, contents)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

struct Studio {
    host: Host,
    admin: String,
}

impl Studio {
    async fn save(&self, address: &str) -> Result<Answer, Box<dyn Error>> {
        self.host
            .send_as(
                &self.admin,
                Method::PUT,
                SAVE,
                Some(&json!({ "address": address, "token": TOKEN })),
            )
            .await
    }

    async fn models(&self) -> Result<String, Box<dyn Error>> {
        Ok(self
            .host
            .send_as(&self.admin, Method::GET, "/api/admin/models", None)
            .await?
            .text)
    }

    async fn saved_address(&self) -> Result<Value, Box<dyn Error>> {
        let view = self
            .host
            .send_as(&self.admin, Method::GET, "/api/settings/connections", None)
            .await?
            .json()?;
        view["cards"]
            .as_array()
            .and_then(|cards| {
                cards
                    .iter()
                    .find(|card| card["connection"] == "student_router")
            })
            .map(|card| card["address"].clone())
            .ok_or_else(|| format!("no student router card in {view}").into())
    }
}

async fn studio(first: &str) -> Result<Studio, Box<dyn Error>> {
    let token_file = private_file("studio-live-router-token", &format!("{TOKEN}\n"))?;
    let config_path = private_file(
        "studio-live.toml",
        &format!(
            r#"
[server]
listen = "127.0.0.1:8080"
metrics_listen = "127.0.0.1:9464"
public_url = "https://studio.example.org"

[database]
url_file = "/etc/reva-studio/database_url"

[blobs]
adapter = "fake"

[inference]
adapter = "vllm_router"
endpoint = "{first}"
token_file = "{}"
"#,
            token_file.display()
        ),
    )?;
    let ports = Ports::from_config(
        Some(&InferenceConfig::VllmRouter {
            endpoint: Url::parse(first)?,
            token_file: token_file.into(),
            default_model: None,
            embedding_models: Vec::new(),
            vision_models: Vec::new(),
            researcher: None,
        }),
        Some(&MetricsConfig::Fake),
        &BlobsConfig::Fake,
        &MessagingConfig::default(),
        &PgPoolOptions::new().connect_lazy_with(PgConnectOptions::new()),
    )?;
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Admin::new(Arc::clone(&ports.inference)))];
    let reconnect = Reconnect {
        config_path,
        clients: ports.live.clone(),
    };
    let (host, _) = host_with_settings(plugins, FromFile::default(), Some(reconnect)).await?;
    let admin = host.sign_in(Persona::Admin).await?;
    Ok(Studio { host, admin })
}

#[tokio::test]
async fn a_new_router_address_serves_the_next_request_without_a_restart() -> TestResult {
    let old = router("old-router-model").await?;
    let new = router("new-router-model").await?;
    let studio = studio(&old.address).await?;
    let before = studio.models().await?;

    let saved = studio.save(&new.address).await?;
    let asked_before = new.asked.load(Ordering::SeqCst);
    let after = studio.models().await?;
    let audit: Vec<(String, String)> =
        sqlx::query_as("SELECT method, path FROM audit_events ORDER BY created_at")
            .fetch_all(studio.host.pool())
            .await?;

    assert!(before.contains("old-router-model"), "{before}");
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    assert!(after.contains("new-router-model"), "{after}");
    assert!(!after.contains("old-router-model"), "{after}");
    assert!(new.asked.load(Ordering::SeqCst) > asked_before);
    assert!(audit.contains(&(
        "SWAP".to_owned(),
        "/api/settings/connections/router.student/in-use".to_owned()
    )));
    assert!(!saved.text.contains(TOKEN));
    Ok(())
}

#[tokio::test]
async fn an_unreachable_router_is_refused_and_the_old_one_stays_in_use() -> TestResult {
    let old = router("old-router-model").await?;
    let studio = studio(&old.address).await?;
    let gone = TcpListener::bind("127.0.0.1:0").await?;
    let unreachable = format!("http://127.0.0.1:{}/student/v1", gone.local_addr()?.port());
    drop(gone);

    let refused = studio.save(&unreachable).await?;
    let after = studio.models().await?;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.text
    );
    assert!(
        refused.text.contains("Nothing was saved"),
        "{}",
        refused.text
    );
    assert!(after.contains("old-router-model"), "{after}");
    assert_eq!(studio.saved_address().await?, Value::Null);
    Ok(())
}

#[tokio::test]
async fn racing_saves_leave_the_saved_router_in_use() -> TestResult {
    let first = router("first-router-model").await?;
    let second = router("second-router-model").await?;
    let studio = studio(&first.address).await?;
    let (one, two) = (first.address.as_str(), second.address.as_str());

    let answers = tokio::join!(
        studio.save(two),
        studio.save(one),
        studio.save(two),
        studio.save(one),
        studio.save(two),
        studio.save(one),
    );
    let saved = studio.saved_address().await?;
    let in_use = studio.models().await?;

    for answer in [
        answers.0, answers.1, answers.2, answers.3, answers.4, answers.5,
    ] {
        let answer = answer?;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    }
    let expected = if saved == two {
        "second-router-model"
    } else {
        "first-router-model"
    };
    assert!(in_use.contains(expected), "{saved} {in_use}");
    Ok(())
}
