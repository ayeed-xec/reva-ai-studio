use std::error::Error;
use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::routing::get;
use serde_json::{Value, json};
use studio_admin::Admin;
use studio_auth::persona::Persona;
use studio_plugin::Plugin;
use studio_ports::fakes::ScriptedInference;
use studio_ports::traces::ModelTraces;
use studio_server::settings::FromFile;
use tokio::net::TcpListener;

use crate::support::{TestResult, host_with_settings};

const PATH: &str = "/api/settings/langfuse";
const PUBLIC_KEY: &str = "pk-lf-fixture";
const SECRET_KEY: &str = "sk-lf-fixture-do-not-show";
const BASIC: &str = "Basic cGstbGYtZml4dHVyZTpzay1sZi1maXh0dXJlLWRvLW5vdC1zaG93";

async fn langfuse() -> Result<String, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let app = Router::new().route(
        "/api/public/projects",
        get(|headers: HeaderMap| async move {
            match headers.get(header::AUTHORIZATION) {
                Some(value) if value.as_bytes() == BASIC.as_bytes() => StatusCode::OK,
                _ => StatusCode::UNAUTHORIZED,
            }
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(address)
}

fn form(host: &str, secret: Option<&str>) -> Value {
    json!({
        "enabled": true,
        "host": host,
        "public_key": PUBLIC_KEY,
        "secret_key": secret,
        "sample_rate": 0.5,
        "capture_content": false,
    })
}

#[tokio::test]
async fn langfuse_settings_apply_at_once_and_the_secret_key_is_never_shown() -> TestResult {
    let plugins: Vec<Box<dyn Plugin>> =
        vec![Box::new(Admin::new(Arc::new(ScriptedInference::new())))];
    let (host, studio) = host_with_settings(plugins, FromFile::default(), None).await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let student = host.sign_in(Persona::Student).await?;
    let address = langfuse().await?;

    let before = host
        .send_as(&admin, Method::GET, PATH, None)
        .await?
        .json()?;
    let refused = host.send_as(&student, Method::GET, PATH, None).await?;
    let saved = host
        .send_as(
            &admin,
            Method::PUT,
            PATH,
            Some(&form(&address, Some(SECRET_KEY))),
        )
        .await?;
    let checked = host
        .send_as(&admin, Method::POST, &format!("{PATH}/check"), None)
        .await?
        .json()?;
    let moved = host
        .send_as(
            &admin,
            Method::PUT,
            PATH,
            Some(&form("https://elsewhere.example", None)),
        )
        .await?;
    let bad_rate = host
        .send_as(
            &admin,
            Method::PUT,
            PATH,
            Some(&json!({ "enabled": true, "host": address, "public_key": PUBLIC_KEY, "sample_rate": 2.0, "capture_content": true })),
        )
        .await?;
    let after = host.send_as(&admin, Method::GET, PATH, None).await?;

    assert_eq!(before["from"], "missing", "{before}");
    assert_eq!(before["enabled"], false, "{before}");
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    assert!(!saved.text.contains(SECRET_KEY));
    assert!(!after.text.contains(SECRET_KEY));
    let view = after.json()?;
    assert_eq!(view["from"], "studio", "{view}");
    assert_eq!(view["host"], address.as_str(), "{view}");
    assert_eq!(view["sample_rate"], 0.5, "{view}");
    assert_eq!(view["capture_content"], false, "{view}");
    assert_eq!(view["secret_key"]["from"], "studio", "{view}");
    assert_eq!(checked["connected"], true, "{checked}");
    assert_eq!(
        moved.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        moved.text
    );
    assert_eq!(
        bad_rate.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        bad_rate.text
    );
    assert!(studio.langfuse.enabled());
    assert!(!studio.langfuse.captures_content());
    let live = studio.langfuse.settings().ok_or("no live settings")?;
    assert!((live.sample_rate - 0.5).abs() < f64::EPSILON);
    assert_eq!(live.secret_key.expose(), SECRET_KEY);
    Ok(())
}
