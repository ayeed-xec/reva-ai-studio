use std::collections::BTreeMap;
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
use studio_server::settings::sign_in::{SignInMode, SignInSettings};
use studio_server::settings::{Connection, FileConnection, FromFile};
use time::Duration;
use tokio::net::TcpListener;

use crate::support::{Answer, Host, Studio, TestResult, host_with_settings};

const CLIENT_SECRET: &str = "fixture-client-secret-do-not-show";
const TOKEN: &str = "fixture-prometheus-token-do-not-show";
const UNREACHABLE_ISSUER: &str = "https://127.0.0.1:1/fixture-tenant/v2.0";

struct Console {
    host: Host,
    studio: Studio,
    admin: String,
}

async fn console(from_file: FromFile) -> Result<Console, Box<dyn Error>> {
    let plugins: Vec<Box<dyn Plugin>> =
        vec![Box::new(Admin::new(Arc::new(ScriptedInference::new())))];
    let (host, studio) = host_with_settings(plugins, from_file, None).await?;
    let admin = host.sign_in(Persona::Admin).await?;
    Ok(Console {
        host,
        studio,
        admin,
    })
}

impl Console {
    async fn admin(
        &self,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        self.host.send_as(&self.admin, method, uri, body).await
    }

    async fn audit_trail(&self) -> Result<String, Box<dyn Error>> {
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT method, path FROM audit_events ORDER BY created_at")
                .fetch_all(self.host.pool())
                .await?;
        Ok(rows
            .into_iter()
            .map(|(method, path)| format!("{method} {path}"))
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

fn entra(secret: Option<&str>) -> Value {
    json!({
        "mode": "entra",
        "issuer": UNREACHABLE_ISSUER,
        "client_id": "fixture-client-id",
        "client_secret": secret,
        "access_contact": "the RACE lab office",
    })
}

fn file_with_entra() -> FromFile {
    FromFile {
        sign_in: Some(SignInSettings {
            mode: SignInMode::Entra,
            issuer: Some(UNREACHABLE_ISSUER.to_owned()),
            client_id: Some("file-client-id".to_owned()),
            access_contact: Some("the RACE lab office".to_owned()),
        }),
        connections: BTreeMap::from([(
            Connection::Prometheus,
            FileConnection {
                address: "https://prometheus.example.org".to_owned(),
                token_file: Some("/etc/reva-studio/prometheus_token".into()),
            },
        )]),
        rancher_cluster: "local".to_owned(),
        langfuse: false,
    }
}

async fn answering(path: &str, token: &str) -> Result<String, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let expected = format!("Bearer {token}");
    let app = Router::new().route(
        path,
        get(move |headers: HeaderMap| async move {
            match headers.get(header::AUTHORIZATION) {
                Some(value) if value.as_bytes() == expected.as_bytes() => StatusCode::OK,
                _ => StatusCode::UNAUTHORIZED,
            }
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(address)
}

async fn prometheus() -> Result<String, Box<dyn Error>> {
    answering("/api/v1/status/buildinfo", TOKEN).await
}

fn card<'a>(view: &'a Value, connection: &str) -> Result<&'a Value, Box<dyn Error>> {
    view["cards"]
        .as_array()
        .and_then(|cards| cards.iter().find(|card| card["connection"] == connection))
        .ok_or_else(|| format!("no {connection} card in {view}").into())
}

#[tokio::test]
async fn only_administrators_open_the_settings() -> TestResult {
    let console = console(FromFile::default()).await?;
    let faculty = console.host.sign_in(Persona::Faculty).await?;

    let refused = console
        .host
        .send_as(&faculty, Method::GET, "/api/settings/sign-in", None)
        .await?;
    let restart = console
        .host
        .send_as(&faculty, Method::POST, "/api/settings/restart", None)
        .await?;
    let faculty_nav = console
        .host
        .send_as(&faculty, Method::GET, "/api/shell/nav", None)
        .await?;
    let allowed = console
        .admin(Method::GET, "/api/settings/sign-in", None)
        .await?;
    let admin_nav = console.admin(Method::GET, "/api/shell/nav", None).await?;

    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(restart.status, StatusCode::FORBIDDEN);
    assert!(!console.studio.restart.requested());
    assert!(!faculty_nav.text.contains("/admin/settings/"));
    assert_eq!(allowed.status, StatusCode::OK, "{}", allowed.text);
    assert!(admin_nav.text.contains("/admin/settings/sign-in"));
    assert!(admin_nav.text.contains("/admin/settings/connections"));
    Ok(())
}

#[tokio::test]
async fn a_client_secret_is_never_shown_logged_or_audited() -> TestResult {
    let console = console(FromFile::default()).await?;

    let saved = console
        .admin(
            Method::PUT,
            "/api/settings/sign-in",
            Some(&entra(Some(CLIENT_SECRET))),
        )
        .await?;
    let viewed = console
        .admin(Method::GET, "/api/settings/sign-in", None)
        .await?;
    let tested = console
        .admin(Method::POST, "/api/settings/sign-in/test", None)
        .await?;
    let turned_on = console
        .admin(Method::POST, "/api/settings/sign-in/turn-on", None)
        .await?;
    let sealed: Vec<(Vec<u8>,)> = sqlx::query_as("SELECT sealed FROM studio_secrets")
        .fetch_all(console.host.pool())
        .await?;
    let audit = console.audit_trail().await?;

    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    assert_eq!(
        saved.json()?["draft"]["client_secret"]["set_by"],
        "Fixture Admin"
    );
    assert_eq!(tested.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(turned_on.status, StatusCode::CONFLICT);
    for answer in [&saved, &viewed, &tested, &turned_on] {
        assert!(!answer.text.contains(CLIENT_SECRET), "{}", answer.text);
    }
    assert_eq!(sealed.len(), 1);
    assert!(
        !sealed[0]
            .0
            .windows(CLIENT_SECRET.len())
            .any(|window| window == CLIENT_SECRET.as_bytes())
    );
    assert!(audit.contains("PUT /api/settings/sign-in"));
    assert!(audit.contains("POST /api/settings/sign-in/test"));
    assert!(audit.contains("POST /api/settings/sign-in/turn-on"));
    assert!(!audit.contains(CLIENT_SECRET));
    Ok(())
}

#[tokio::test]
async fn single_sign_on_needs_a_client_secret_the_first_time() -> TestResult {
    let console = console(FromFile::default()).await?;

    let without = console
        .admin(Method::PUT, "/api/settings/sign-in", Some(&entra(None)))
        .await?;
    console
        .admin(
            Method::PUT,
            "/api/settings/sign-in",
            Some(&entra(Some(CLIENT_SECRET))),
        )
        .await?;
    let kept = console
        .admin(Method::PUT, "/api/settings/sign-in", Some(&entra(None)))
        .await?;

    assert_eq!(without.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(without.text.contains("client secret"), "{}", without.text);
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.text);
    Ok(())
}

#[tokio::test]
async fn a_value_saved_in_the_studio_wins_over_the_file() -> TestResult {
    let console = console(file_with_entra()).await?;

    let before = console
        .admin(Method::GET, "/api/settings/sign-in", None)
        .await?
        .json()?;
    console
        .admin(
            Method::PUT,
            "/api/settings/sign-in",
            Some(&json!({ "mode": "local" })),
        )
        .await?;
    let turned_on = console
        .admin(Method::POST, "/api/settings/sign-in/turn-on", None)
        .await?;
    let after = turned_on.json()?;

    assert_eq!(before["now"]["source"], "file");
    assert_eq!(before["file"]["client_id"], "file-client-id");
    assert_eq!(turned_on.status, StatusCode::OK, "{}", turned_on.text);
    assert_eq!(after["now"]["source"], "studio");
    assert_eq!(after["now"]["method"], "local");
    assert_eq!(after["now"]["turned_on"]["saved_by"], "Fixture Admin");
    Ok(())
}

#[tokio::test]
async fn the_draft_says_whether_it_differs_from_the_sign_in_in_force() -> TestResult {
    let console = console(file_with_entra()).await?;

    let local = console
        .admin(
            Method::PUT,
            "/api/settings/sign-in",
            Some(&json!({ "mode": "local" })),
        )
        .await?
        .json()?;
    let turned_on = console
        .admin(Method::POST, "/api/settings/sign-in/turn-on", None)
        .await?
        .json()?;
    let changed = console
        .admin(
            Method::PUT,
            "/api/settings/sign-in",
            Some(&entra(Some("fixture-secret"))),
        )
        .await?
        .json()?;

    assert_eq!(local["draft"]["differs"], true);
    assert_eq!(turned_on["draft"]["differs"], false);
    assert_eq!(changed["draft"]["differs"], true);
    Ok(())
}

#[tokio::test]
async fn a_connection_saved_in_the_studio_is_checked_and_in_use_at_once() -> TestResult {
    let console = console(file_with_entra()).await?;
    let address = prometheus().await?;

    let listed = console
        .admin(Method::GET, "/api/settings/connections", None)
        .await?
        .json()?;
    console.host.clock.advance(Duration::minutes(1));
    let saved = console
        .admin(
            Method::PUT,
            "/api/settings/connections/prometheus",
            Some(&json!({ "address": format!("{address}/"), "token": TOKEN })),
        )
        .await?;
    let checked = console
        .admin(
            Method::POST,
            "/api/settings/connections/prometheus/check",
            None,
        )
        .await?;
    let restart = console
        .admin(Method::POST, "/api/settings/restart", None)
        .await?;
    let audit = console.audit_trail().await?;

    let from_file = card(&listed, "prometheus")?;
    assert_eq!(from_file["address_from"], "file");
    assert_eq!(from_file["token"]["from"], "file");
    assert_eq!(card(&listed, "cluster")?["address_from"], "missing");
    let from_studio = saved.json()?;
    assert_eq!(from_studio["address"], address);
    assert_eq!(from_studio["address_from"], "studio");
    assert_eq!(from_studio["token"]["from"], "studio");
    assert!(from_studio.get("waiting_for_restart").is_none());
    assert_eq!(
        checked.json()?,
        json!({ "connected": true, "message": "Connected. Prometheus at 127.0.0.1 answered." })
    );
    assert_eq!(restart.status, StatusCode::ACCEPTED);
    assert!(console.studio.restart.requested());
    for text in [&saved.text, &checked.text, &audit] {
        assert!(!text.contains(TOKEN), "{text}");
    }
    assert!(audit.contains("POST /api/settings/connections/prometheus/check"));
    Ok(())
}

#[tokio::test]
async fn a_hugging_face_token_is_kept_encrypted_and_used_without_a_restart() -> TestResult {
    let console = console(FromFile::default()).await?;
    let token = "fixture-hugging-face-token-do-not-show";
    let address = answering("/api/whoami-v2", token).await?;
    console.host.clock.advance(Duration::minutes(1));

    let saved = console
        .admin(
            Method::PUT,
            "/api/settings/connections/hugging_face",
            Some(&json!({ "address": address, "token": token })),
        )
        .await?;
    let stored: Vec<(String, Vec<u8>)> = sqlx::query_as("SELECT name, sealed FROM studio_secrets")
        .fetch_all(console.host.pool())
        .await?;
    let audit = console.audit_trail().await?;

    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    let card = saved.json()?;
    assert_eq!(card["connection"], "hugging_face");
    assert_eq!(card["token"]["from"], "studio");
    assert!(card.get("waiting_for_restart").is_none());
    let (_, sealed) = stored
        .iter()
        .find(|(name, _)| name == "huggingface.token")
        .ok_or("the token was not stored")?;
    assert!(
        !sealed
            .windows(token.len())
            .any(|window| window == token.as_bytes())
    );
    for text in [&saved.text, &audit] {
        assert!(!text.contains(token), "{text}");
    }
    Ok(())
}

#[tokio::test]
async fn a_refused_token_is_reported_in_plain_words() -> TestResult {
    let console = console(FromFile::default()).await?;
    let address = prometheus().await?;

    let refused = console
        .admin(
            Method::PUT,
            "/api/settings/connections/prometheus",
            Some(&json!({ "address": address, "token": "fixture-wrong-token" })),
        )
        .await?;
    let listed = console
        .admin(Method::GET, "/api/settings/connections", None)
        .await?
        .json()?;
    let missing = console
        .admin(
            Method::POST,
            "/api/settings/connections/cluster/check",
            None,
        )
        .await?;

    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused.json()?["message"],
        "127.0.0.1 answered but did not accept the token. Paste a fresh token and save, then check again. Nothing was saved; the studio keeps using the connection it had."
    );
    assert_eq!(card(&listed, "prometheus")?["address_from"], "missing");
    assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        missing
            .text
            .contains("No address is set for the Rancher server yet")
    );
    Ok(())
}

#[tokio::test]
async fn a_saved_token_is_never_sent_to_a_new_address() -> TestResult {
    let console = console(file_with_entra()).await?;
    let address = prometheus().await?;
    let path = "/api/settings/connections/prometheus";

    let without_token = console
        .admin(Method::PUT, path, Some(&json!({ "address": address })))
        .await?;
    console
        .admin(
            Method::PUT,
            path,
            Some(&json!({ "address": address, "token": TOKEN })),
        )
        .await?;
    let same_address = console
        .admin(
            Method::PUT,
            path,
            Some(&json!({ "address": format!("{address}/") })),
        )
        .await?;
    let moved = console
        .admin(
            Method::PUT,
            path,
            Some(&json!({ "address": "https://elsewhere.example" })),
        )
        .await?;
    let checked = console
        .admin(Method::POST, &format!("{path}/check"), None)
        .await?
        .json()?;

    assert_eq!(
        without_token.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        without_token.text
    );
    assert!(
        without_token
            .text
            .contains("Paste the token for Prometheus again")
    );
    assert_eq!(same_address.status, StatusCode::OK, "{}", same_address.text);
    assert_eq!(
        moved.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        moved.text
    );
    assert_eq!(checked["connected"], true, "{checked}");
    Ok(())
}

#[tokio::test]
async fn plain_http_is_refused_except_on_this_machine() -> TestResult {
    let console = console(FromFile::default()).await?;
    let token = "fixture-router-token-do-not-show";
    let router = answering("/student/v1/models", token).await?;
    let save = |address: &str| json!({ "address": address, "token": token });

    let remote = console
        .admin(
            Method::PUT,
            "/api/settings/connections/student_router",
            Some(&save("http://router.example.org/student/v1")),
        )
        .await?;
    let local = console
        .admin(
            Method::PUT,
            "/api/settings/connections/student_router",
            Some(&save(&format!("{router}/student/v1"))),
        )
        .await?;

    assert_eq!(
        remote.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        remote.text
    );
    assert_eq!(local.status, StatusCode::OK, "{}", local.text);
    Ok(())
}

#[tokio::test]
async fn a_malformed_address_is_refused_before_it_is_saved() -> TestResult {
    let console = console(FromFile::default()).await?;

    let answer = console
        .admin(
            Method::PUT,
            "/api/settings/connections/cluster",
            Some(&json!({ "address": "rancher.example.org" })),
        )
        .await?;
    let listed = console
        .admin(Method::GET, "/api/settings/connections", None)
        .await?
        .json()?;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(answer.text.contains("starting with https://"));
    assert_eq!(card(&listed, "cluster")?["address_from"], "missing");
    Ok(())
}

const GROUP: &str = "1b2c3d4e-0000-4a5b-8c6d-7e8f9a0b1c2d";

fn group_path() -> String {
    format!("/api/settings/sign-in/groups/{GROUP}")
}

fn rules(domains: &[&str], default_role: &str) -> Value {
    json!({ "accepted_domains": domains, "default_role": default_role })
}

#[tokio::test]
async fn only_administrators_change_who_may_sign_in() -> TestResult {
    let console = console(FromFile::default()).await?;
    let faculty = console.host.sign_in(Persona::Faculty).await?;
    let mapped = console
        .admin(
            Method::PUT,
            &group_path(),
            Some(&json!({ "role": "faculty" })),
        )
        .await?;

    let attempts = [
        (
            Method::PUT,
            "/api/settings/sign-in/rules".to_owned(),
            Some(rules(&[], "admin")),
        ),
        (Method::PUT, group_path(), Some(json!({ "role": "admin" }))),
        (Method::DELETE, group_path(), None),
    ];
    for (method, path, body) in attempts {
        let refused = console
            .host
            .send_as(&faculty, method.clone(), &path, body.as_ref())
            .await?;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{method} {path}");
    }

    assert_eq!(mapped.status, StatusCode::OK, "{}", mapped.text);
    let view = console
        .admin(Method::GET, "/api/settings/sign-in", None)
        .await?
        .json()?;
    assert_eq!(
        view["rules"]["accepted_domains"],
        json!(["reva.edu.in", "race.reva.edu.in"])
    );
    assert_eq!(view["rules"]["default_role"], "inference_only");
    assert_eq!(
        view["rules"]["groups"],
        json!([{ "group": GROUP, "role": "faculty" }])
    );
    Ok(())
}

#[tokio::test]
async fn the_sign_in_rules_offer_every_global_role_and_no_scoped_one() -> TestResult {
    let console = console(FromFile::default()).await?;

    let view = console
        .admin(Method::GET, "/api/settings/sign-in", None)
        .await?
        .json()?;

    let offered: Vec<&str> = view["rules"]["roles"]
        .as_array()
        .ok_or("no roles are offered")?
        .iter()
        .filter_map(|role| role["key"].as_str())
        .collect();
    for key in [
        "admin",
        "faculty",
        "researcher",
        "student",
        "inference_only",
    ] {
        assert!(offered.contains(&key), "{key} is missing from {offered:?}");
    }
    assert!(!offered.contains(&"lab_lead"), "{offered:?}");
    assert_eq!(view["rules"]["groups"], json!([]));
    assert_eq!(view["rules"]["file_groups"], json!([]));
    Ok(())
}

#[tokio::test]
async fn accepted_domains_and_the_default_role_are_saved_and_audited() -> TestResult {
    let console = console(FromFile::default()).await?;
    let path = "/api/settings/sign-in/rules";

    let saved = console
        .admin(
            Method::PUT,
            path,
            Some(&rules(
                &[" @REVA.edu.in ", "partner.example.org"],
                "student",
            )),
        )
        .await?;
    let malformed = console
        .admin(
            Method::PUT,
            path,
            Some(&rules(&["not a domain"], "student")),
        )
        .await?;
    let scoped = console
        .admin(
            Method::PUT,
            path,
            Some(&rules(&["reva.edu.in"], "lab_lead")),
        )
        .await?;
    let unknown = console
        .admin(Method::PUT, path, Some(&rules(&["reva.edu.in"], "nobody")))
        .await?;
    let after_refusals = console
        .admin(Method::GET, "/api/settings/sign-in", None)
        .await?
        .json()?;
    let unrestricted = console
        .admin(Method::PUT, path, Some(&rules(&[], "inference_only")))
        .await?;

    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    for refused in [&malformed, &scoped, &unknown] {
        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            refused.text
        );
    }
    assert_eq!(
        after_refusals["rules"]["accepted_domains"],
        json!(["reva.edu.in", "partner.example.org"])
    );
    assert_eq!(after_refusals["rules"]["default_role"], "student");
    assert_eq!(unrestricted.json()?["rules"]["accepted_domains"], json!([]));
    assert!(
        console
            .audit_trail()
            .await?
            .contains("PUT /api/settings/sign-in/rules")
    );
    Ok(())
}

#[tokio::test]
async fn a_directory_group_is_mapped_edited_removed_and_audited() -> TestResult {
    let console = console(FromFile::default()).await?;
    let role = |key: &str| json!({ "role": key });

    let added = console
        .admin(Method::PUT, &group_path(), Some(&role("faculty")))
        .await?;
    let edited = console
        .admin(Method::PUT, &group_path(), Some(&role("researcher")))
        .await?;
    let unknown_role = console
        .admin(Method::PUT, &group_path(), Some(&role("nobody")))
        .await?;
    let scoped_role = console
        .admin(Method::PUT, &group_path(), Some(&role("batch_teacher")))
        .await?;
    let odd_group = console
        .admin(
            Method::PUT,
            "/api/settings/sign-in/groups/all%20staff",
            Some(&role("faculty")),
        )
        .await?;
    let removed = console.admin(Method::DELETE, &group_path(), None).await?;
    let removed_again = console.admin(Method::DELETE, &group_path(), None).await?;

    assert_eq!(added.status, StatusCode::OK, "{}", added.text);
    assert_eq!(
        added.json()?["rules"]["groups"],
        json!([{ "group": GROUP, "role": "faculty" }])
    );
    assert_eq!(
        edited.json()?["rules"]["groups"],
        json!([{ "group": GROUP, "role": "researcher" }])
    );
    for refused in [&unknown_role, &scoped_role, &odd_group, &removed_again] {
        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            refused.text
        );
    }
    assert_eq!(removed.status, StatusCode::OK, "{}", removed.text);
    assert_eq!(removed.json()?["rules"]["groups"], json!([]));
    let audit = console.audit_trail().await?;
    assert!(audit.contains(&format!("PUT {}", group_path())), "{audit}");
    assert!(
        audit.contains(&format!("DELETE {}", group_path())),
        "{audit}"
    );
    Ok(())
}
