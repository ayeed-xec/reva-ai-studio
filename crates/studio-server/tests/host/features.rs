use std::convert::Infallible;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::{Method, StatusCode};
use axum::routing::get;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use studio_auth::persona::Persona;
use studio_people::People;
use studio_plugin::events::SampleSignalled;
use studio_plugin::{
    IdempotencyKey, Job, JobHandler, Permission, Plugin, PluginState, PolicyField, PolicyOption,
    Routes, Subscription, UserId,
};
use studio_server::runner::{JobOutcome, JobRunner};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::support::{Host, TestResult, host, r0_host};

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

const TURNED_OFF: &str = "This feature is turned off by your administrator.";

const STUDENTS_MAY_SHARE: PolicyField = PolicyField::flag(
    "probe.students_share",
    "Students may share",
    "Students can share what they make with their batch.",
    false,
);

const SPACE: PolicyField = PolicyField::number(
    "probe.space_mb",
    "Space for each student",
    "How much each student may keep.",
    (1, 10_000),
    500,
    "MB",
);

const GPU: PolicyField = PolicyField::choice(
    "probe.gpu",
    "Who runs on the GPU",
    "Choose who may start GPU runs.",
    &[
        PolicyOption {
            value: "researchers",
            label: "Researchers only",
        },
        PolicyOption {
            value: "everyone",
            label: "Researchers and students",
        },
    ],
    "researchers",
);

const BATCHES: PolicyField = PolicyField::batches(
    "probe.batches",
    "Batches that may use it",
    "Every batch, or only the ones you choose.",
);

struct Probe {
    heard: mpsc::UnboundedSender<String>,
}

#[derive(Serialize, Deserialize)]
struct Tidy {}

impl Job for Tidy {
    const KIND: &'static str = "probe.tidy";
}

#[derive(Serialize, Deserialize)]
struct Wind {}

impl Job for Wind {
    const KIND: &'static str = "probe.wind_down";
}

async fn policy(State(state): State<PluginState>) -> Json<Value> {
    let policy = state.policy();
    Json(json!({
        "share": policy.flag(&STUDENTS_MAY_SHARE),
        "space": policy.number(&SPACE),
        "gpu": policy.choice(&GPU),
        "batches": policy.batches(&BATCHES),
    }))
}

impl Plugin for Probe {
    fn id(&self) -> &'static str {
        "probe"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[]
    }

    fn routes(&self) -> Routes {
        Routes::new().route("/policy", Permission::SHELL_NAVIGATE, get(policy))
    }

    fn title(&self) -> &'static str {
        "Probe"
    }

    fn summary(&self) -> &'static str {
        "A feature used only by these tests."
    }

    fn policies(&self) -> &'static [PolicyField] {
        &[STUDENTS_MAY_SHARE, SPACE, GPU, BATCHES]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        vec![
            JobHandler::new(|_: Tidy, _state| async { Ok::<(), Infallible>(()) }),
            JobHandler::new(|_: Wind, _state| async { Ok::<(), Infallible>(()) }).also_while_off(),
        ]
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        let heard = self.heard.clone();
        vec![Subscription::new(
            "probe.listen",
            move |event: SampleSignalled, _state| {
                let heard = heard.clone();
                async move { heard.send(event.text).map_err(|error| error.to_string()) }
            },
        )]
    }
}

struct Probed {
    host: Host,
    admin: String,
    heard: mpsc::UnboundedReceiver<String>,
}

async fn probed() -> Outcome<Probed> {
    let (sender, heard) = mpsc::unbounded_channel();
    let host = host(vec![
        Box::new(Probe { heard: sender }),
        Box::new(People::new()),
    ])
    .await?;
    let admin = host.sign_in(Persona::Admin).await?;
    Ok(Probed { host, admin, heard })
}

impl Probed {
    async fn save(&self, feature: &str, body: &Value) -> Outcome<(StatusCode, Value)> {
        let answer = self
            .host
            .send_as(
                &self.admin,
                Method::PUT,
                &format!("/api/settings/features/{feature}"),
                Some(body),
            )
            .await?;
        Ok((answer.status, answer.json()?))
    }

    async fn read(&self, uri: &str) -> Outcome<Value> {
        let answer = self
            .host
            .send_as(&self.admin, Method::GET, uri, None)
            .await?;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        answer.json()
    }
}

fn labels(nav: &Value) -> Vec<String> {
    nav["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|section| section["entries"].as_array().into_iter().flatten())
        .filter_map(|entry| entry["label"].as_str().map(str::to_owned))
        .collect()
}

async fn switch(host: &Host, admin: &str, feature: &str, on: bool) -> Outcome<Value> {
    let answer = host
        .send_as(
            admin,
            Method::PUT,
            &format!("/api/settings/features/{feature}"),
            Some(&json!({ "on": on })),
        )
        .await?;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    answer.json()
}

#[tokio::test]
async fn switching_a_feature_off_hides_it_and_refuses_its_routes_until_it_is_back_on() -> TestResult
{
    let r0 = r0_host().await?;
    let host = &r0.host;
    let admin = host.sign_in(Persona::Admin).await?;
    let nav = host
        .send_as(&admin, Method::GET, "/api/shell/nav", None)
        .await?;
    assert!(labels(&nav.json()?).contains(&"GPU monitoring".to_owned()));

    let off = switch(host, &admin, "monitoring", false).await?;

    assert_eq!(
        off["changes"],
        json!([{ "field": "on", "label": "Turned on", "before": true, "after": false }])
    );
    assert_eq!(off["feature"]["on"], false);
    let nav = host
        .send_as(&admin, Method::GET, "/api/shell/nav", None)
        .await?;
    let hidden = nav.json()?;
    assert!(!labels(&hidden).contains(&"GPU monitoring".to_owned()));
    assert_eq!(hidden["off"], json!(["monitoring"]));
    let refused = host
        .send_as(&admin, Method::GET, "/api/monitoring/alerts", None)
        .await?;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(
        refused.json()?,
        json!({ "code": "feature_off", "message": TURNED_OFF })
    );
    let me = host
        .send_as(&admin, Method::GET, "/api/auth/me", None)
        .await?
        .json()?;
    let permissions: Vec<&str> = me["permissions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    assert!(permissions.contains(&"roles.manage"));
    assert!(
        !permissions
            .iter()
            .any(|name| name.starts_with("monitoring."))
    );

    switch(host, &admin, "monitoring", true).await?;

    let back = host
        .send_as(&admin, Method::GET, "/api/monitoring/alerts", None)
        .await?;
    assert_eq!(back.status, StatusCode::OK, "{}", back.text);
    let nav = host
        .send_as(&admin, Method::GET, "/api/shell/nav", None)
        .await?;
    assert!(labels(&nav.json()?).contains(&"GPU monitoring".to_owned()));
    Ok(())
}

#[tokio::test]
async fn the_features_needed_to_sign_in_and_manage_people_stay_on() -> TestResult {
    let probed = probed().await?;

    let (status, body) = probed.save("people", &json!({ "on": false })).await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "always_on");
    let list = probed.read("/api/settings/features").await?;
    let cards: Vec<(String, bool, bool)> = list["features"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|card| {
            (
                card["id"].as_str().unwrap_or_default().to_owned(),
                card["always_on"] == true,
                card["on"] == true,
            )
        })
        .collect();
    assert_eq!(
        cards,
        [
            ("probe".to_owned(), false, true),
            ("people".to_owned(), true, true),
            ("researcher".to_owned(), false, true)
        ]
    );
    assert!(probed.host.state.features.is_on("people"));
    Ok(())
}

#[tokio::test]
async fn saved_policy_values_reach_the_plugin_at_once() -> TestResult {
    let probed = probed().await?;
    assert_eq!(
        probed.read("/api/probe/policy").await?,
        json!({ "share": false, "space": 500, "gpu": "researchers", "batches": { "all": true, "batches": [] } })
    );
    let batch = Uuid::now_v7();

    let (status, body) = probed
        .save(
            "probe",
            &json!({ "on": true, "policy": {
                "probe.students_share": true,
                "probe.space_mb": 2000,
                "probe.gpu": "everyone",
                "probe.batches": { "all": false, "batches": [batch] },
            } }),
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["changes"].as_array().map(Vec::len), Some(4));
    assert_eq!(
        probed.read("/api/probe/policy").await?,
        json!({ "share": true, "space": 2000, "gpu": "everyone", "batches": { "all": false, "batches": [batch] } })
    );
    let card = &body["feature"];
    assert_eq!(card["policies"][1]["key"], "probe.space_mb");
    assert_eq!(card["policies"][1]["kind"], "number");
    assert_eq!(card["policies"][1]["value"], 2000);
    Ok(())
}

#[tokio::test]
async fn a_value_outside_what_the_policy_allows_is_refused_and_nothing_changes() -> TestResult {
    let probed = probed().await?;

    for policy in [
        json!({ "probe.space_mb": 0 }),
        json!({ "probe.gpu": "anyone" }),
        json!({ "probe.students_share": "yes" }),
        json!({ "probe.batches": { "all": false, "batches": [] } }),
        json!({ "probe.unknown": true }),
    ] {
        let (status, body) = probed
            .save("probe", &json!({ "on": false, "policy": policy }))
            .await?;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["code"], "invalid_setting");
    }

    assert!(probed.host.state.features.is_on("probe"));
    let (status, _) = probed.save("nothing", &json!({ "on": true })).await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn every_change_is_kept_with_who_made_it() -> TestResult {
    let probed = probed().await?;
    let body = json!({ "on": false, "policy": { "probe.space_mb": 750 } });

    probed.save("probe", &body).await?;
    let (_, unchanged) = probed.save("probe", &body).await?;

    assert_eq!(unchanged["changes"], json!([]));
    let rows: Vec<(String, String, Value, Value, String)> = sqlx::query_as(
        "SELECT c.feature, c.field, c.before, c.after, u.display_name \
         FROM studio_feature_changes c JOIN users u ON u.id = c.changed_by ORDER BY c.field",
    )
    .fetch_all(probed.host.pool())
    .await?;
    let kept: Vec<(&str, &str, &Value, &Value, &str)> = rows
        .iter()
        .map(|(feature, field, before, after, by)| {
            (feature.as_str(), field.as_str(), before, after, by.as_str())
        })
        .collect();
    assert_eq!(
        kept,
        [
            ("probe", "on", &json!(true), &json!(false), "Fixture Admin"),
            (
                "probe",
                "probe.space_mb",
                &json!(500),
                &json!(750),
                "Fixture Admin"
            ),
        ]
    );
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events \
         WHERE method = 'PUT' AND path = '/api/settings/features/probe' AND status = 200",
    )
    .fetch_one(probed.host.pool())
    .await?;
    assert_eq!(audited, 2);
    Ok(())
}

#[tokio::test]
async fn background_tasks_wait_while_their_feature_is_off_and_run_when_it_is_back_on() -> TestResult
{
    let probed = probed().await?;
    let state = probed.host.state.clone();
    let runner = JobRunner::new(
        state.clone(),
        probed.host.metrics.clone(),
        probed.host.registry.jobs(),
    );
    let tidy = state
        .jobs
        .enqueue(&Tidy {}, &IdempotencyKey::new("tidy")?)
        .await?;
    probed.save("probe", &json!({ "on": false })).await?;

    let work = probed
        .read("/api/settings/features/probe/running-work")
        .await?;
    assert_eq!(
        work["work"],
        json!([
            "1 background task is waiting. It waits while this is off and runs when it is back on."
        ])
    );
    assert_eq!(runner.tick().await?, None);
    let wind = state
        .jobs
        .enqueue(&Wind {}, &IdempotencyKey::new("wind")?)
        .await?;
    assert_eq!(runner.tick().await?, Some(JobOutcome::Succeeded(wind)));
    assert_eq!(runner.tick().await?, None);

    probed.save("probe", &json!({ "on": true })).await?;

    assert_eq!(runner.tick().await?, Some(JobOutcome::Succeeded(tidy)));
    Ok(())
}

#[tokio::test]
async fn event_handlers_rest_while_their_feature_is_off() -> TestResult {
    let mut probed = probed().await?;
    let signal = |text: &str| SampleSignalled {
        user: UserId::from_uuid(Uuid::nil()),
        text: text.to_owned(),
    };
    probed.save("probe", &json!({ "on": false })).await?;

    probed.host.state.publish(&signal("while off"));
    let missed = tokio::time::timeout(Duration::from_millis(300), probed.heard.recv()).await;
    assert!(missed.is_err(), "{missed:?}");

    probed.save("probe", &json!({ "on": true })).await?;
    probed.host.state.publish(&signal("back on"));
    let heard = tokio::time::timeout(Duration::from_secs(5), probed.heard.recv()).await?;
    assert_eq!(heard.as_deref(), Some("back on"));
    Ok(())
}

#[tokio::test]
async fn only_holders_of_the_features_permission_see_or_change_features() -> TestResult {
    let probed = probed().await?;
    let faculty = probed.host.sign_in(Persona::Faculty).await?;

    let read = probed
        .host
        .send_as(&faculty, Method::GET, "/api/settings/features", None)
        .await?;
    let change = probed
        .host
        .send_as(
            &faculty,
            Method::PUT,
            "/api/settings/features/probe",
            Some(&json!({ "on": false })),
        )
        .await?;

    assert_eq!(read.status, StatusCode::FORBIDDEN);
    assert_eq!(change.status, StatusCode::FORBIDDEN);
    assert!(probed.host.state.features.is_on("probe"));
    Ok(())
}

#[tokio::test]
async fn saved_switches_and_rules_are_read_back_when_the_studio_starts_again() -> TestResult {
    let probed = probed().await?;
    probed
        .save(
            "probe",
            &json!({ "on": false, "policy": { "probe.space_mb": 750 } }),
        )
        .await?;

    let after_restart = studio_plugin::Features::new();
    studio_server::settings::features::load(
        probed.host.pool(),
        &studio_server::router::feature_list(&probed.host.registry, None),
        &after_restart,
    )
    .await?;

    assert!(!after_restart.is_on("probe"));
    assert!(after_restart.is_on("people"));
    assert_eq!(after_restart.policy().number(&SPACE), 750);
    assert_eq!(
        after_restart.policy().number(&SPACE),
        probed.host.state.policy().number(&SPACE)
    );
    Ok(())
}

struct TrainingQueue;

impl Plugin for TrainingQueue {
    fn id(&self) -> &'static str {
        "queue"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[]
    }

    fn routes(&self) -> Routes {
        Routes::new()
    }

    fn nav(&self) -> &'static [studio_plugin::NavEntry] {
        &[studio_plugin::NavEntry {
            section: "Research",
            label: "Training jobs",
            path: "/experiments",
            permission: Permission::SHELL_NAVIGATE,
        }]
    }
}

async fn researcher_nav(host: &Host, cookie: &str) -> Outcome<Value> {
    let answer = host
        .send_as(cookie, Method::GET, "/api/shell/nav", None)
        .await?;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    answer.json()
}

#[tokio::test]
async fn the_researcher_phase_is_off_until_an_admin_turns_it_on() -> TestResult {
    let host = host(vec![Box::new(TrainingQueue)]).await?;
    let list = studio_server::router::feature_list(&host.registry, None);
    studio_server::settings::features::load(host.pool(), &list, &host.state.features).await?;
    let admin = host.sign_in(Persona::Admin).await?;

    let before = researcher_nav(&host, &admin).await?;
    assert!(!before.to_string().contains("/experiments"), "{before}");
    assert!(
        before["off"]
            .as_array()
            .is_some_and(|off| off.contains(&json!("researcher")))
    );
    let cards = host
        .send_as(&admin, Method::GET, "/api/settings/features", None)
        .await?
        .json()?;
    let card = cards["features"]
        .as_array()
        .and_then(|cards| cards.iter().find(|card| card["id"] == "researcher"))
        .ok_or("the researcher phase has no card")?;
    assert_eq!(card["title"], "Researcher phase");
    assert_eq!(card["on"], false);

    let turned = host
        .send_as(
            &admin,
            Method::PUT,
            "/api/settings/features/researcher",
            Some(&json!({ "on": true })),
        )
        .await?;
    assert_eq!(turned.status, StatusCode::OK, "{}", turned.text);
    let after = researcher_nav(&host, &admin).await?;
    assert!(after.to_string().contains("/experiments"), "{after}");
    assert!(
        after
            .get("off")
            .is_none_or(|off| !off.to_string().contains("researcher"))
    );

    let after_restart = studio_plugin::Features::new();
    studio_server::settings::features::load(host.pool(), &list, &after_restart).await?;
    assert!(after_restart.is_on("researcher"));
    Ok(())
}
