use std::error::Error;
use std::sync::Arc;

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use studio_admin::Admin;
use studio_auth::persona::Persona;
use studio_plugin::Plugin;
use studio_ports::fakes::ScriptedInference;
use studio_ports::inference::{InferenceError, ModelId, Tier};
use time::Duration;

use crate::support::{Answer, Host, TestResult, host};

const STUDENT_CHAT: &str = "student-chat-8b";
const RESEARCHER_CHAT: &str = "researcher-chat-70b";

struct Console {
    host: Host,
    inference: Arc<ScriptedInference>,
    admin: String,
}

async fn console() -> Result<Console, Box<dyn Error>> {
    let inference = Arc::new(
        ScriptedInference::new()
            .with_chat_model(Tier::Student, ModelId::new(STUDENT_CHAT)?)
            .with_embedding_model(Tier::Student, ModelId::new("student-embed")?)
            .with_chat_model(Tier::Researcher, ModelId::new(RESEARCHER_CHAT)?),
    );
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Admin::new(inference.clone()))];
    let host = host(plugins).await?;
    let admin = host.sign_in(Persona::Admin).await?;
    Ok(Console {
        host,
        inference,
        admin,
    })
}

fn settings(in_flight: i64) -> Value {
    json!({
        "student_in_flight_requests": in_flight,
        "student_max_input_tokens": 1536,
        "student_max_output_tokens": 256,
        "class_group_size": 20,
        "notebook_cpu_cores": 2,
        "notebook_memory_gib": 4,
        "students_train_on_gpu": false,
        "admin_contact": "ailab-help@example.edu, room 214",
    })
}

fn switch(current: &str, requested: &str) -> Value {
    json!({
        "tier": "student",
        "current": current,
        "requested": requested,
        "reason": "Year 3 NLP needs a longer context window",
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

    async fn entries(&self, query: &str) -> Result<Vec<Value>, Box<dyn Error>> {
        let answer = self
            .admin(Method::GET, &format!("/api/admin/audit{query}"), None)
            .await?;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        Ok(answer.json()?["entries"]
            .as_array()
            .cloned()
            .unwrap_or_default())
    }
}

fn field<'a>(entries: &'a [Value], name: &str) -> Vec<&'a str> {
    entries
        .iter()
        .filter_map(|entry| entry[name].as_str())
        .collect()
}

fn exported_request_ids(document: &str) -> Vec<&str> {
    document
        .split("\r\n")
        .skip(1)
        .filter(|line| !line.is_empty())
        .filter_map(|line| line.rsplit(',').next())
        .collect()
}

#[tokio::test]
async fn every_admin_write_appears_in_the_audit_log_with_who_made_it() -> TestResult {
    let console = console().await?;

    console
        .admin(Method::PUT, "/api/admin/settings", Some(&settings(2)))
        .await?;
    console.host.clock.advance(Duration::minutes(1));
    let requested = console
        .admin(
            Method::POST,
            "/api/admin/model-switches",
            Some(&switch(STUDENT_CHAT, "student-chat-14b")),
        )
        .await?;
    assert_eq!(requested.status, StatusCode::CREATED, "{}", requested.text);
    let id = requested.json()?["id"]
        .as_str()
        .ok_or("the switch has no id")?
        .to_owned();
    console.host.clock.advance(Duration::minutes(1));
    let resolved = console
        .admin(
            Method::POST,
            &format!("/api/admin/model-switches/{id}/resolution"),
            Some(
                &json!({ "outcome": "completed", "note": "Switched by the cluster administrator" }),
            ),
        )
        .await?;
    assert_eq!(resolved.status, StatusCode::OK, "{}", resolved.text);

    let entries = console.entries("?action=/api/admin").await?;

    assert_eq!(
        field(&entries, "path"),
        [
            format!("/api/admin/model-switches/{id}/resolution").as_str(),
            "/api/admin/model-switches",
            "/api/admin/settings"
        ]
    );
    assert_eq!(field(&entries, "method"), ["POST", "POST", "PUT"]);
    let statuses: Vec<Option<u64>> = entries
        .iter()
        .map(|entry| entry["status"].as_u64())
        .collect();
    assert_eq!(statuses, [Some(200), Some(201), Some(200)]);
    for entry in &entries {
        assert_eq!(entry["actor"]["display_name"], "Fixture Admin");
        assert_eq!(entry["plugin"], "admin");
    }
    Ok(())
}

#[tokio::test]
async fn export_holds_exactly_the_entries_of_every_page_of_the_filtered_view() -> TestResult {
    let console = console().await?;
    for in_flight in 0..101 {
        console.host.clock.advance(Duration::seconds(1));
        console
            .admin(
                Method::PUT,
                "/api/admin/settings",
                Some(&settings(in_flight % 8 + 1)),
            )
            .await?;
    }
    console
        .admin(
            Method::POST,
            "/api/admin/model-switches",
            Some(&switch(STUDENT_CHAT, "student-chat-14b")),
        )
        .await?;

    let first = console
        .admin(Method::GET, "/api/admin/audit?action=PUT", None)
        .await?
        .json()?;
    let cursor = first["next_cursor"]
        .as_str()
        .ok_or("the first page has no link to older entries")?;
    let second = console
        .admin(
            Method::GET,
            &format!("/api/admin/audit?action=PUT&cursor={cursor}"),
            None,
        )
        .await?
        .json()?;
    let export = console
        .admin(Method::GET, "/api/admin/audit/export?action=PUT", None)
        .await?;

    let mut viewed = first["entries"].as_array().cloned().unwrap_or_default();
    assert_eq!(viewed.len(), 100);
    viewed.extend(second["entries"].as_array().cloned().unwrap_or_default());
    assert_eq!(second["next_cursor"], Value::Null);
    assert_eq!(export.status, StatusCode::OK, "{}", export.text);
    assert_eq!(
        export
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/csv; charset=utf-8")
    );
    assert_eq!(field(&viewed, "request_id").len(), 101);
    assert_eq!(
        exported_request_ids(&export.text),
        field(&viewed, "request_id")
    );
    Ok(())
}

#[tokio::test]
async fn narrows_the_log_by_actor_and_time_range() -> TestResult {
    let console = console().await?;
    let faculty = console.host.sign_in(Persona::Faculty).await?;
    console.host.clock.advance(Duration::hours(1));
    console
        .admin(Method::PUT, "/api/admin/settings", Some(&settings(3)))
        .await?;
    let refused = console
        .host
        .send_as(
            &faculty,
            Method::PUT,
            "/api/admin/settings",
            Some(&settings(8)),
        )
        .await?;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);

    let actors = console
        .admin(Method::GET, "/api/admin/audit/actors", None)
        .await?
        .json()?;
    let admin_id = actors["actors"]
        .as_array()
        .and_then(|actors| {
            actors
                .iter()
                .find(|actor| actor["display_name"] == "Fixture Admin")
        })
        .and_then(|actor| actor["id"].as_str())
        .ok_or("the admin is not among the actors")?
        .to_owned();
    let by_admin = console
        .entries(&format!("?actor={admin_id}&action=settings"))
        .await?;
    let after_half_past_nine = console
        .entries("?from=2026-12-01T09:30:00Z&to=2026-12-01T10:30:00Z")
        .await?;
    let before_half_past_nine = console.entries("?to=2026-12-01T09:30:00Z").await?;

    assert_eq!(by_admin.len(), 1);
    assert_eq!(by_admin[0]["status"], 200);
    assert_eq!(
        field(&after_half_past_nine, "path"),
        ["/api/admin/settings", "/api/admin/settings"]
    );
    assert_eq!(
        after_half_past_nine
            .iter()
            .map(|entry| entry["status"].clone())
            .collect::<Vec<_>>(),
        [json!(403), json!(200)]
    );
    assert_eq!(
        field(&before_half_past_nine, "path"),
        ["/api/auth/local/sign-in", "/api/auth/local/sign-in"]
    );
    Ok(())
}

#[tokio::test]
async fn a_sign_in_names_the_person_and_says_what_happened() -> TestResult {
    let console = console().await?;
    console.host.sign_in(Persona::Faculty).await?;

    let sign_ins = console.entries("?action=sign-in&area=host").await?;

    assert_ne!(sign_ins.len(), 0);
    assert!(
        sign_ins
            .iter()
            .all(|entry| entry["summary"] == "Signed in with a password")
    );
    assert!(
        sign_ins
            .iter()
            .any(|entry| entry["actor"]["display_name"] == "Fixture Faculty"),
        "{sign_ins:?}"
    );
    Ok(())
}

#[tokio::test]
async fn refused_anonymous_calls_are_hidden_unless_asked_for() -> TestResult {
    let console = console().await?;
    let refused = console
        .host
        .send(
            Method::POST,
            "/api/auth/local/sign-in",
            None,
            Some(&json!({ "username": "nobody", "password": "not-a-password" })),
        )
        .await?;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED, "{}", refused.text);

    let shown = console.entries("?area=host").await?;
    let everything = console
        .entries("?area=host&anonymous_refusals=true")
        .await?;

    assert!(
        shown.iter().all(|entry| entry["status"] != 401),
        "{shown:?}"
    );
    let anonymous: Vec<&Value> = everything
        .iter()
        .filter(|entry| entry["status"] == 401)
        .collect();
    assert_eq!(anonymous.len(), 1, "{everything:?}");
    assert_eq!(anonymous[0]["actor"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn refuses_a_time_range_that_ends_before_it_starts() -> TestResult {
    let console = console().await?;

    let answer = console
        .admin(
            Method::GET,
            "/api/admin/audit?from=2026-12-01T10:00:00Z&to=2026-12-01T09:00:00Z",
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(answer.json()?["code"], "invalid_audit_query");
    Ok(())
}

#[tokio::test]
async fn settings_start_at_the_defaults_and_keep_what_an_admin_saves() -> TestResult {
    let console = console().await?;

    let before = console
        .admin(Method::GET, "/api/admin/settings", None)
        .await?
        .json()?;
    console.host.clock.advance(Duration::minutes(5));
    let saved = console
        .admin(Method::PUT, "/api/admin/settings", Some(&settings(4)))
        .await?;
    let after = console
        .admin(Method::GET, "/api/admin/settings", None)
        .await?
        .json()?;

    assert_eq!(before["settings"]["student_in_flight_requests"], 1);
    assert_eq!(before["changed"], Value::Null);
    assert_eq!(
        before["ranges"]["student_max_input_tokens"],
        json!({ "min": 128, "max": 65535 })
    );
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    assert_eq!(after["settings"], settings(4));
    assert_eq!(after["changed"]["by"]["display_name"], "Fixture Admin");
    assert_eq!(after["changed"]["at"], "2026-12-01T09:05:00Z");
    Ok(())
}

#[tokio::test]
async fn refuses_a_setting_outside_its_range_and_keeps_the_saved_value() -> TestResult {
    let console = console().await?;
    console
        .admin(Method::PUT, "/api/admin/settings", Some(&settings(2)))
        .await?;

    let refused = console
        .admin(Method::PUT, "/api/admin/settings", Some(&settings(12)))
        .await?;
    let after = console
        .admin(Method::GET, "/api/admin/settings", None)
        .await?
        .json()?;

    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.json()?["code"], "invalid_setting");
    assert_eq!(after["settings"]["student_in_flight_requests"], 2);
    Ok(())
}

#[tokio::test]
async fn catalogue_lists_both_router_tiers_and_says_which_one_did_not_answer() -> TestResult {
    let console = console().await?;

    let healthy = console
        .admin(Method::GET, "/api/admin/models", None)
        .await?
        .json()?;
    console
        .inference
        .faults()
        .fail_next_call(InferenceError::Unavailable("connection refused".to_owned()));
    let degraded = console
        .admin(Method::GET, "/api/admin/models", None)
        .await?
        .json()?;

    assert_eq!(healthy["tiers"][0]["tier"], "student");
    assert_eq!(
        healthy["tiers"][0]["models"].as_array().map(Vec::len),
        Some(2)
    );
    assert_eq!(
        healthy["tiers"][1]["models"][0],
        json!({ "id": RESEARCHER_CHAT, "kind": "chat" })
    );
    assert_eq!(degraded["tiers"][0]["models"], json!([]));
    assert!(
        degraded["tiers"][0]["problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("connection refused"))
    );
    assert_eq!(degraded["tiers"][1]["problem"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn a_second_switch_on_a_tier_waits_until_the_first_is_resolved() -> TestResult {
    let console = console().await?;
    let path = "/api/admin/model-switches";

    let first = console
        .admin(
            Method::POST,
            path,
            Some(&switch(STUDENT_CHAT, "student-chat-14b")),
        )
        .await?;
    let second = console
        .admin(
            Method::POST,
            path,
            Some(&switch(STUDENT_CHAT, "student-chat-32b")),
        )
        .await?;
    let id = first.json()?["id"]
        .as_str()
        .ok_or("the switch has no id")?
        .to_owned();
    let resolution = format!("{path}/{id}/resolution");
    let withdrawn = json!({ "outcome": "withdrawn", "note": "The class moved to next term" });
    let withdraw = console
        .admin(Method::POST, &resolution, Some(&withdrawn))
        .await?;
    let again = console
        .admin(Method::POST, &resolution, Some(&withdrawn))
        .await?;
    let third = console
        .admin(
            Method::POST,
            path,
            Some(&switch(STUDENT_CHAT, "student-chat-32b")),
        )
        .await?;
    let listed = console.admin(Method::GET, path, None).await?.json()?;

    assert_eq!(first.status, StatusCode::CREATED);
    assert_eq!(second.status, StatusCode::CONFLICT);
    assert_eq!(second.json()?["code"], "switch_waiting");
    assert_eq!(withdraw.status, StatusCode::OK);
    assert_eq!(
        withdraw.json()?["resolution"]["by"]["display_name"],
        "Fixture Admin"
    );
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.json()?["code"], "switch_resolved");
    assert_eq!(third.status, StatusCode::CREATED);
    let states: Vec<&str> = listed["switches"]
        .as_array()
        .map(|switches| {
            switches
                .iter()
                .filter_map(|switch| switch["state"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(states, ["requested", "withdrawn"]);
    Ok(())
}

#[tokio::test]
async fn refuses_to_switch_away_from_a_model_the_router_does_not_serve() -> TestResult {
    let console = console().await?;

    let refused = console
        .admin(
            Method::POST,
            "/api/admin/model-switches",
            Some(&switch("retired-model", "student-chat-14b")),
        )
        .await?;
    let missing = console
        .admin(
            Method::POST,
            "/api/admin/model-switches/0190c4a2-0000-7000-8000-000000000000/resolution",
            Some(&json!({ "outcome": "completed", "note": "Done" })),
        )
        .await?;

    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.json()?["code"], "invalid_switch");
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn only_admins_reach_the_admin_console() -> TestResult {
    let console = console().await?;
    let faculty = console.host.sign_in(Persona::Faculty).await?;
    let student = console.host.sign_in(Persona::Student).await?;

    for path in [
        "/api/admin/settings",
        "/api/admin/models",
        "/api/admin/audit",
        "/api/admin/audit/export",
        "/api/admin/backups",
    ] {
        for cookie in [&faculty, &student] {
            let answer = console
                .host
                .send_as(cookie, Method::GET, path, None)
                .await?;
            assert_eq!(answer.status, StatusCode::FORBIDDEN, "{path}");
        }
        let answer = console.admin(Method::GET, path, None).await?;
        assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.text);
    }
    Ok(())
}

#[tokio::test]
async fn everyone_signed_in_sees_how_to_reach_the_administrators() -> TestResult {
    let console = console().await?;
    let student = console.host.sign_in(Persona::Student).await?;

    let unset = console
        .host
        .send_as(&student, Method::GET, "/api/admin/contact", None)
        .await?
        .json()?;
    console
        .admin(Method::PUT, "/api/admin/settings", Some(&settings(2)))
        .await?;
    let set = console
        .host
        .send_as(&student, Method::GET, "/api/admin/contact", None)
        .await?
        .json()?;

    assert_eq!(unset, json!({ "contact": null }));
    assert_eq!(
        set,
        json!({ "contact": "ailab-help@example.edu, room 214" })
    );
    Ok(())
}

const ARCHIVE_SHA256: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

impl Console {
    async fn backup_finished(&self, ago: Duration, error: Option<&str>) -> TestResult {
        let finished = self.host.state.clock.now() - ago;
        let succeeded = error.is_none();
        sqlx::query(
            "INSERT INTO admin_backup_runs
                 (id, started_at, finished_at, outcome, archive_name, size_bytes, sha256,
                  table_count, file_count, error)
             VALUES ($1, $2, $3, $4::admin_backup_outcome, $5, $6, $7, $8, $9, $10)",
        )
        .bind(uuid::Uuid::now_v7())
        .bind(finished - Duration::minutes(4))
        .bind(finished)
        .bind(if succeeded { "succeeded" } else { "failed" })
        .bind(succeeded.then_some("studio-backup-20261130T210000Z.tar"))
        .bind(succeeded.then_some(52_428_800_i64))
        .bind(succeeded.then_some(ARCHIVE_SHA256))
        .bind(succeeded.then_some(146_i32))
        .bind(succeeded.then_some(1_204_i32))
        .bind(error)
        .execute(self.host.pool())
        .await?;
        Ok(())
    }

    async fn backups(&self) -> Result<Value, Box<dyn Error>> {
        let answer = self.admin(Method::GET, "/api/admin/backups", None).await?;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        assert!(!answer.text.contains(ARCHIVE_SHA256));
        answer.json()
    }
}

#[tokio::test]
async fn shows_last_nights_backup_with_its_size_and_counts_and_no_warning() -> TestResult {
    let console = console().await?;
    console.backup_finished(Duration::hours(12), None).await?;

    let backups = console.backups().await?;

    assert_eq!(backups["state"], "fresh");
    assert_eq!(backups["warning"], Value::Null);
    assert_eq!(
        backups["last_success"]["archive_name"],
        "studio-backup-20261130T210000Z.tar"
    );
    assert_eq!(backups["last_success"]["size_bytes"], 52_428_800);
    assert_eq!(backups["last_success"]["table_count"], 146);
    assert_eq!(backups["last_success"]["file_count"], 1204);
    assert_eq!(backups["last_success"]["archive_removed"], false);
    assert_eq!(backups["last_success"]["copy"], Value::Null);
    assert_eq!(backups["runs"].as_array().map(Vec::len), Some(1));
    assert_eq!(backups["runs"][0]["outcome"], "succeeded");
    Ok(())
}

#[tokio::test]
async fn warns_once_the_newest_successful_backup_is_older_than_26_hours() -> TestResult {
    let console = console().await?;
    console.backup_finished(Duration::hours(25), None).await?;

    let in_time = console.backups().await?;
    console.host.clock.advance(Duration::minutes(61));
    let late = console.backups().await?;

    assert_eq!(in_time["state"], "fresh");
    assert_eq!(late["state"], "stale");
    assert_eq!(
        late["warning"],
        "The newest successful backup is more than 26 hours old, so last night's backup did not run or did not finish"
    );
    assert_eq!(late["last_success"]["outcome"], "succeeded");
    Ok(())
}

#[tokio::test]
async fn warns_when_the_last_backup_failed_and_says_why() -> TestResult {
    let console = console().await?;
    console.backup_finished(Duration::hours(24), None).await?;
    console
        .backup_finished(
            Duration::minutes(10),
            Some("pg_dump failed: connection refused"),
        )
        .await?;

    let backups = console.backups().await?;

    assert_eq!(backups["state"], "failed");
    assert_eq!(
        backups["warning"],
        "The last backup failed, so the studio's newest data is not backed up"
    );
    assert_eq!(backups["runs"][0]["outcome"], "failed");
    assert_eq!(
        backups["runs"][0]["error"],
        "pg_dump failed: connection refused"
    );
    assert_eq!(backups["runs"][0]["archive_name"], Value::Null);
    assert_eq!(backups["runs"][1]["outcome"], "succeeded");
    assert_eq!(backups["last_success"]["outcome"], "succeeded");
    Ok(())
}

#[tokio::test]
async fn warns_when_no_backup_has_been_recorded() -> TestResult {
    let console = console().await?;

    let backups = console.backups().await?;

    assert_eq!(backups["state"], "never");
    assert_eq!(
        backups["warning"],
        "No successful backup has been recorded yet"
    );
    assert_eq!(backups["last_success"], Value::Null);
    assert_eq!(backups["runs"], json!([]));
    Ok(())
}
