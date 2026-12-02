use std::error::Error;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_access::Access;
use studio_auth::persona::Persona;
use studio_plugin::{Clock, Permission, Plugin, Routes};
use time::Duration;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::support::{Host, TestResult, host};

const REVIEW: Permission = Permission::new("teaching.review");

struct Teaching;

impl Plugin for Teaching {
    fn id(&self) -> &'static str {
        "teaching"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[REVIEW]
    }

    fn scoped_permissions(&self) -> &'static [Permission] {
        &[REVIEW]
    }

    fn routes(&self) -> Routes {
        Routes::new()
    }
}

struct Studio {
    host: Host,
    admin: String,
    student: String,
}

async fn studio() -> Result<Studio, Box<dyn Error>> {
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Access), Box::new(Teaching)];
    let host = host(plugins).await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let student = host.sign_in(Persona::Student).await?;
    Ok(Studio {
        host,
        admin,
        student,
    })
}

impl Studio {
    async fn admin(
        &self,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<(StatusCode, Value), Box<dyn Error>> {
        let answer = self.host.send_as(&self.admin, method, uri, body).await?;
        let json = if answer.text.is_empty() {
            Value::Null
        } else {
            answer.json()?
        };
        Ok((answer.status, json))
    }

    async fn person(&self, name: &str) -> Result<Value, Box<dyn Error>> {
        let (_, body) = self
            .admin(Method::GET, "/api/access/assignments", None)
            .await?;
        body["people"]
            .as_array()
            .and_then(|people| people.iter().find(|person| person["display_name"] == name))
            .cloned()
            .ok_or_else(|| format!("{name} is not listed").into())
    }
}

#[tokio::test]
async fn an_admin_creates_a_role_gives_it_for_one_batch_and_finds_it_in_history() -> TestResult {
    let studio = studio().await?;
    let (status, role) = studio
        .admin(
            Method::POST,
            "/api/access/roles",
            Some(&json!({
                "name": "Lab assistant",
                "description": "Helps in one batch.",
                "scope": "batch",
                "permissions": ["teaching.review"],
            })),
        )
        .await?;
    assert_eq!(status, StatusCode::CREATED, "{role}");

    let student = studio.person("Fixture Student").await?;
    let batch = Uuid::now_v7();
    let until = (studio.host.clock.now() + Duration::days(30)).format(&Rfc3339)?;
    let (status, assignment) = studio
        .admin(
            Method::POST,
            "/api/access/assignments",
            Some(&json!({
                "user": student["id"],
                "role": role["id"],
                "scope": { "kind": "batch", "id": batch },
                "expires_at": until,
            })),
        )
        .await?;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");

    let (_, history) = studio
        .admin(Method::GET, "/api/access/history", None)
        .await?;
    let changes = history["changes"].as_array().ok_or("no changes")?;
    let assigned = changes
        .iter()
        .find(|change| change["action"] == "assigned" && change["role_name"] == "Lab assistant")
        .ok_or("the assignment is not in history")?;
    assert_eq!(assigned["role_name"], "Lab assistant");
    assert_eq!(assigned["actor"]["display_name"], "Fixture Admin");
    assert_eq!(assigned["person"]["display_name"], "Fixture Student");
    assert_eq!(assigned["scope"], json!({ "kind": "batch", "id": batch }));
    Ok(())
}

#[tokio::test]
async fn the_last_admin_cannot_remove_their_own_admin_role_and_is_told_why() -> TestResult {
    let studio = studio().await?;
    let admin = studio.person("Fixture Admin").await?;
    let held = admin["assignments"][0]["id"].clone();

    let (status, body) = studio
        .admin(
            Method::DELETE,
            &format!("/api/access/assignments/{}", held.as_str().ok_or("no id")?),
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "last_admin");
    assert_eq!(
        body["message"],
        "You are the last person who can manage roles. Give the Admin role to someone else first."
    );
    Ok(())
}

#[tokio::test]
async fn the_catalogue_lists_which_permissions_a_batch_role_may_hold() -> TestResult {
    let studio = studio().await?;

    let (_, body) = studio
        .admin(Method::GET, "/api/access/catalogue", None)
        .await?;

    let review = body["permissions"]
        .as_array()
        .and_then(|all| all.iter().find(|entry| entry["key"] == "teaching.review"))
        .ok_or("the permission is missing")?;
    assert_eq!(review["scopable"], true);
    Ok(())
}

#[tokio::test]
async fn someone_without_the_roles_permissions_is_refused_reading_and_writing() -> TestResult {
    let studio = studio().await?;

    for (method, uri) in [
        (Method::GET, "/api/access/roles"),
        (Method::GET, "/api/access/history"),
        (Method::POST, "/api/access/roles"),
    ] {
        let answer = studio
            .host
            .send_as(&studio.student, method, uri, Some(&json!({})))
            .await?;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{uri}");
    }
    Ok(())
}
