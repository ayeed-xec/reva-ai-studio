use std::collections::BTreeMap;
use std::error::Error;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::json;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use studio_auth::http::SIGN_OUT_PATH;
use studio_auth::persona::Persona;
use studio_messaging::config::MessagingConfig;
use studio_plugin::{Permission, Plugin};
use studio_sample::Sample;
use studio_server::adapters::Ports;
use studio_server::config::{BlobsConfig, InferenceConfig, MetricsConfig};
use studio_server::registry;

use uuid::Uuid;

use crate::support::{Host, TestResult, answer, caller, host, host_serving, request};

const METHODS: [Method; 5] = [
    Method::GET,
    Method::POST,
    Method::PUT,
    Method::PATCH,
    Method::DELETE,
];
const PERSONAS: [Persona; 4] = [
    Persona::Student,
    Persona::Faculty,
    Persona::Researcher,
    Persona::Admin,
];

fn production_plugins() -> Result<Vec<Box<dyn Plugin>>, Box<dyn Error>> {
    let ports = Ports::from_config(
        Some(&InferenceConfig::Fake),
        Some(&MetricsConfig::Fake),
        &BlobsConfig::Fake,
        &MessagingConfig::default(),
        &PgPoolOptions::new().connect_lazy_with(PgConnectOptions::new()),
    )?;
    Ok(registry::compiled_in(&ports, Vec::new())?)
}

fn concrete(path: &str) -> String {
    path.split('/')
        .map(|segment| {
            if segment.starts_with('{') {
                "0190c0de-0000-7000-8000-000000000001"
            } else {
                segment
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn guarded_paths(host: &Host) -> BTreeMap<String, Vec<Permission>> {
    let mut paths: BTreeMap<String, Vec<Permission>> = BTreeMap::new();
    for (id, routes) in host.registry.routes() {
        for route in routes.iter() {
            paths
                .entry(format!("/api/{id}{}", concrete(route.path())))
                .or_default()
                .push(route.permission());
        }
    }
    paths
        .entry("/api/shell/nav".to_owned())
        .or_default()
        .push(Permission::SHELL_NAVIGATE);
    paths
}

fn holds_any(held: &[String], permissions: &[Permission]) -> bool {
    held.iter().any(|held| {
        permissions
            .iter()
            .any(|permission| permission.name() == held)
    })
}

async fn permissions_of(host: &Host, persona: Persona) -> Result<Vec<String>, Box<dyn Error>> {
    Ok(studio_auth::roles::roles(host.pool())
        .await?
        .into_iter()
        .find(|role| role.key.as_str() == persona.key())
        .ok_or("a built-in role is missing")?
        .permissions)
}

async fn refusals(
    host: &Host,
    cookie: Option<&str>,
    path: &str,
    refused: StatusCode,
) -> Result<bool, Box<dyn Error>> {
    let mut asked = false;
    for method in METHODS {
        let answer = match cookie {
            Some(cookie) => {
                host.send_as(cookie, method.clone(), path, Some(&json!({})))
                    .await?
            }
            None => {
                host.send(method.clone(), path, None, Some(&json!({})))
                    .await?
            }
        };
        assert!(
            answer.status == refused || answer.status == StatusCode::METHOD_NOT_ALLOWED,
            "{method} {path} answered {} instead of {refused}: {}",
            answer.status,
            answer.text
        );
        asked |= answer.status == refused;
    }
    Ok(asked)
}

#[tokio::test]
async fn every_production_route_refuses_strangers_and_personas_without_its_permission() -> TestResult
{
    let host = host(production_plugins()?).await?;
    let mut cookies = Vec::new();
    for persona in PERSONAS {
        let held = permissions_of(&host, persona).await?;
        cookies.push((persona, held, host.sign_in(persona).await?));
    }
    let paths = guarded_paths(&host);
    assert!(paths.len() > 40, "only {} routes were found", paths.len());

    for (path, permissions) in &paths {
        assert!(
            refusals(&host, None, path, StatusCode::UNAUTHORIZED).await?,
            "{path} never asked a stranger to sign in"
        );
        for (persona, _, cookie) in cookies
            .iter()
            .filter(|(_, held, _)| !holds_any(held, permissions))
        {
            assert!(
                refusals(&host, Some(cookie), path, StatusCode::FORBIDDEN).await?,
                "{path} never refused a {} without {permissions:?}",
                persona.label()
            );
        }
    }
    Ok(())
}

fn write_from(site: Option<&str>, origin: Option<&str>) -> Result<Request<Body>, Box<dyn Error>> {
    let mut request = request(
        Method::POST,
        "/api/sample/signals",
        Some(caller(&[Permission::new("sample.signal")])),
        Some(&json!({ "text": "hello" })),
    )?;
    let headers = request.headers_mut();
    headers.insert(header::HOST, "studio.example.org".parse()?);
    if let Some(site) = site {
        headers.insert("sec-fetch-site", site.parse()?);
    }
    if let Some(origin) = origin {
        headers.insert(header::ORIGIN, origin.parse()?);
    }
    Ok(request)
}

#[tokio::test]
async fn refuses_a_change_a_browser_sends_from_another_site() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;

    for (site, origin) in [
        (Some("cross-site"), None),
        (Some("same-site"), Some("https://notebooks.example.org")),
        (None, Some("https://elsewhere.example.net")),
        (None, Some("null")),
    ] {
        let refused = answer(&host.app, write_from(site, origin)?).await?;

        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{site:?} {origin:?}");
        assert_eq!(refused.json()?["code"], "cross_site_request");
    }
    Ok(())
}

#[tokio::test]
async fn accepts_a_change_from_the_studio_page_or_a_program() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;

    for (site, origin) in [
        (Some("same-origin"), Some("https://studio.example.org")),
        (Some("none"), None),
        (None, Some("https://studio.example.org")),
        (None, None),
    ] {
        let accepted = answer(&host.app, write_from(site, origin)?).await?;

        assert_eq!(accepted.status, StatusCode::ACCEPTED, "{site:?} {origin:?}");
    }
    Ok(())
}

#[tokio::test]
async fn refuses_signing_out_from_another_site() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let mut sign_out = request(Method::POST, SIGN_OUT_PATH, None, None)?;
    sign_out
        .headers_mut()
        .insert("sec-fetch-site", "cross-site".parse()?);

    let refused = answer(&host.app, sign_out).await?;

    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn every_answer_carries_the_browser_security_headers() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;

    for answer in [
        host.send(Method::GET, "/api/sample/caller", None, None)
            .await?,
        host.send(Method::GET, "/api/timetable", None, None).await?,
        host.send(Method::GET, "/healthz", None, None).await?,
    ] {
        let policy = answer
            .headers
            .get(header::CONTENT_SECURITY_POLICY)
            .ok_or("no Content-Security-Policy")?
            .to_str()?;
        assert!(policy.contains("frame-ancestors 'none'"), "{policy}");
        assert!(policy.contains("object-src 'none'"), "{policy}");
        assert_eq!(answer.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(
            answer.headers[header::REFERRER_POLICY],
            "strict-origin-when-cross-origin"
        );
    }
    Ok(())
}

#[tokio::test]
async fn the_web_app_folder_never_serves_a_file_outside_it() -> TestResult {
    let outside = std::env::temp_dir().join(format!("studio-outside-{}", Uuid::new_v4()));
    let web_dir = outside.join("web");
    std::fs::create_dir_all(&web_dir)?;
    std::fs::write(web_dir.join("index.html"), "<div id=\"root\"></div>")?;
    std::fs::write(outside.join("database_url"), "fixture-database-secret")?;
    let host = host_serving(vec![Box::new(Sample)], Some(&web_dir)).await?;

    for path in [
        "/../database_url",
        "/%2e%2e/database_url",
        "/..%2fdatabase_url",
        "/assets/..%2f..%2fdatabase_url",
        "/%2e%2e%5cdatabase_url",
    ] {
        let answer = host.send(Method::GET, path, None, None).await?;

        assert!(
            !answer.text.contains("fixture-database-secret"),
            "{path} served a file outside the web app folder"
        );
    }
    Ok(())
}

#[tokio::test]
async fn the_web_app_page_is_checked_for_a_new_version_on_every_visit() -> TestResult {
    let web_dir = std::env::temp_dir().join(format!("studio-web-{}", Uuid::new_v4()));
    std::fs::create_dir_all(web_dir.join("assets"))?;
    std::fs::write(web_dir.join("index.html"), "<div id=\"root\"></div>")?;
    std::fs::write(web_dir.join("assets/app.js"), "console.log(1)")?;
    let host = host_serving(vec![Box::new(Sample)], Some(&web_dir)).await?;

    for path in ["/", "/admin/settings"] {
        let answer = host.send(Method::GET, path, None, None).await?;
        assert_eq!(answer.headers[header::CACHE_CONTROL], "no-cache", "{path}");
    }
    let script = host.send(Method::GET, "/assets/app.js", None, None).await?;
    assert!(script.headers.get(header::CACHE_CONTROL).is_none());
    Ok(())
}
