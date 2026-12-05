mod delivery;
mod settings;

use std::collections::BTreeMap;
use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::{Method, StatusCode};
use axum::routing::post;
use serde::Deserialize;
use serde_json::{Value, json};
use studio_notifications::{CONFIGURE, Notifications, SET_PREFERENCES};
use studio_plugin::events::NotificationRequested;
use studio_plugin::{Caller, Permission, Plugin, PluginState, Routes, UserId};
use studio_ports::fakes::{CollectingNotifier, InMemoryRoster, InMemorySubmissions};
use studio_ports::notifier::ChannelName;
use studio_server::runner::{JobOutcome, JobRunner};
use uuid::Uuid;

use crate::support::{Answer, Host, host};

const RELEASE: Permission = Permission::new("grading.release");

struct Grading;

#[derive(Deserialize)]
struct Release {
    student: UserId,
    submission: String,
}

async fn release(State(state): State<PluginState>, Json(release): Json<Release>) -> StatusCode {
    state.publish(&NotificationRequested {
        recipient: release.student,
        topic: "grading.released",
        reference: release.submission,
        facts: BTreeMap::from([
            ("lab", "Intro to NumPy".to_owned()),
            ("score", "18 of 20".to_owned()),
        ]),
    });
    StatusCode::ACCEPTED
}

impl Plugin for Grading {
    fn id(&self) -> &'static str {
        "grading"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[RELEASE]
    }

    fn routes(&self) -> Routes {
        Routes::new().route("/releases", RELEASE, post(release))
    }
}

pub struct Studio {
    pub host: Host,
    pub notifier: Arc<CollectingNotifier>,
    pub runner: JobRunner,
}

pub async fn studio() -> Result<Studio, Box<dyn Error>> {
    studio_sending_mail(true).await
}

pub async fn studio_sending_mail(mail_ready: bool) -> Result<Studio, Box<dyn Error>> {
    let notifier = Arc::new(CollectingNotifier::new());
    let channels = vec![ChannelName::new("gpu-operations")?];
    let host = host(vec![
        Box::new(
            Notifications::new(
                notifier.clone(),
                channels,
                Arc::new(InMemoryRoster::new()),
                Arc::new(InMemorySubmissions::new()),
            )
            .mail_ready(mail_ready),
        ),
        Box::new(Grading),
    ])
    .await?;
    let runner = JobRunner::new(
        host.state.clone(),
        host.metrics.clone(),
        host.registry.jobs(),
    );
    Ok(Studio {
        host,
        notifier,
        runner,
    })
}

impl Studio {
    pub async fn person(&self, name: &str, email: Option<&str>) -> Result<UserId, Box<dyn Error>> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(name)
            .bind(email)
            .execute(self.host.pool())
            .await?;
        Ok(UserId::from_uuid(id))
    }

    pub async fn as_person(
        &self,
        user: UserId,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        let caller = Caller::new(user, [SET_PREFERENCES]);
        self.host.send(method, uri, Some(caller), body).await
    }

    pub async fn as_admin(
        &self,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        let caller = Caller::new(UserId::from_uuid(Uuid::now_v7()), [CONFIGURE]);
        self.host.send(method, uri, Some(caller), body).await
    }

    pub async fn add_released_template(&self) -> Result<(), Box<dyn Error>> {
        let answer = self
            .as_admin(
                Method::PUT,
                "/api/notifications/templates/grading.released",
                Some(&json!({
                    "subject": "Grade released for {{lab}}",
                    "body": "You scored {{score}} on {{lab}}.",
                })),
            )
            .await?;
        if answer.status != StatusCode::OK {
            return Err(format!("saving the template answered {}", answer.status).into());
        }
        Ok(())
    }

    pub async fn release_grade(
        &self,
        student: UserId,
        submission: &str,
    ) -> Result<Answer, Box<dyn Error>> {
        let caller = Caller::new(UserId::from_uuid(Uuid::now_v7()), [RELEASE]);
        self.host
            .send(
                Method::POST,
                "/api/grading/releases",
                Some(caller),
                Some(&json!({ "student": student, "submission": submission })),
            )
            .await
    }

    pub async fn next_attempt(&self) -> Result<JobOutcome, Box<dyn Error>> {
        for _ in 0..100 {
            if let Some(outcome) = self.runner.tick().await? {
                return Ok(outcome);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Err("no delivery job became due within two seconds".into())
    }

    pub async fn log(&self) -> Result<Vec<Value>, Box<dyn Error>> {
        let answer = self
            .as_admin(Method::GET, "/api/notifications/deliveries", None)
            .await?;
        Ok(answer.json()?["deliveries"]
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    pub async fn log_with(&self, entries: usize) -> Result<Vec<Value>, Box<dyn Error>> {
        for _ in 0..100 {
            let log = self.log().await?;
            if log.len() >= entries {
                return Ok(log);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Err(format!("the delivery log did not reach {entries} entries within two seconds").into())
    }
}
