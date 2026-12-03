use std::error::Error;
use std::sync::Arc;

use reqwest::StatusCode;
use serde_json::{Map, Value, json};
use studio_extension::extension::{Extension, routes};
use studio_extension::fake_host::FakeHost;
use studio_extension::token::Persona;
use tokio::net::TcpListener;

type TestResult = Result<(), Box<dyn Error>>;

struct Running {
    host: FakeHost,
    extension_url: String,
    http: reqwest::Client,
}

impl Running {
    async fn start() -> Result<Self, Box<dyn Error>> {
        let manifest = labfeedback::manifest()?;
        let host = FakeHost::start(manifest.clone(), 0, Persona::Student).await?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let extension_url = format!("http://{}", listener.local_addr()?);
        host.set_base_url(&extension_url);
        let extension = Arc::new(Extension::new(
            manifest.clone(),
            host.url(),
            host.installation_token(),
            &host.webhook_secret(),
        )?);
        tokio::spawn(async move {
            axum::serve(
                listener,
                routes(&manifest, Some(labfeedback::router(extension))),
            )
            .await
        });
        Ok(Self {
            host,
            extension_url,
            http: reqwest::Client::new(),
        })
    }

    fn page(&self, path: &str) -> String {
        format!("{}/api/ext/labfeedback{path}", self.host.url())
    }

    async fn get(&self, path: &str) -> Result<String, Box<dyn Error>> {
        let response = self.http.get(self.page(path)).send().await?;
        assert_eq!(response.status(), StatusCode::OK);
        Ok(response.text().await?)
    }

    async fn send_feedback(&self, form: &[(&str, &str)]) -> Result<String, Box<dyn Error>> {
        let response = self
            .http
            .post(self.page("/feedback"))
            .form(form)
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::OK);
        Ok(response.text().await?)
    }

    async fn publish_lab(&self, lab_id: &str, title: &str) -> Result<StatusCode, Box<dyn Error>> {
        Ok(self
            .host
            .deliver("labs.published", lab(lab_id, title))
            .await?)
    }
}

fn lab(lab_id: &str, title: &str) -> Map<String, Value> {
    let mut data = Map::new();
    data.insert("lab_id".to_owned(), json!(lab_id));
    data.insert("title".to_owned(), json!(title));
    data
}

const LAB: &str = "0193f7a2-1111-7000-8000-000000000002";

#[tokio::test]
async fn students_rate_a_published_lab_and_faculty_read_the_average() -> TestResult {
    let running = Running::start().await?;
    assert!(
        running
            .get("/feedback")
            .await?
            .contains("No labs to rate yet")
    );

    assert_eq!(
        running.publish_lab(LAB, "Tokenisers").await?,
        StatusCode::OK
    );
    assert!(
        running
            .get("/feedback")
            .await?
            .contains("<h2 id=\"lab-0\">Tokenisers</h2>")
    );

    let answer = running
        .send_feedback(&[("lab", LAB), ("rating", "4"), ("comment", "Clear steps <3")])
        .await?;
    assert!(answer.contains("Your feedback on Tokenisers is saved."));
    assert!(answer.contains("You rated this 4 out of 5."));

    let results = running.get("/results").await?;
    assert!(results.contains("<strong>4.0 out of 5</strong> from 1 student"));
    assert!(results.contains("Clear steps &lt;3"));
    assert!(!results.contains("Asha Rao"));
    assert!(
        running
            .get("/results?names=shown")
            .await?
            .contains("Asha Rao")
    );
    Ok(())
}

#[tokio::test]
async fn a_second_rating_replaces_the_first() -> TestResult {
    let running = Running::start().await?;
    running.publish_lab(LAB, "Tokenisers").await?;
    running
        .send_feedback(&[("lab", LAB), ("rating", "2")])
        .await?;
    running
        .send_feedback(&[("lab", LAB), ("rating", "5")])
        .await?;
    assert!(
        running
            .get("/results")
            .await?
            .contains("<strong>5.0 out of 5</strong> from 1 student")
    );
    Ok(())
}

#[tokio::test]
async fn explains_what_to_fix_when_feedback_is_incomplete() -> TestResult {
    let running = Running::start().await?;
    running.publish_lab(LAB, "Tokenisers").await?;
    let missing = running
        .send_feedback(&[("lab", LAB), ("comment", "ok")])
        .await?;
    assert!(missing.contains("role=\"alert\">Pick a rating from 1 to 5"));
    let unknown = running
        .send_feedback(&[("lab", "someone-else"), ("rating", "3")])
        .await?;
    assert!(unknown.contains("That lab is no longer in the list."));
    assert!(running.get("/results").await?.contains("No feedback yet."));
    Ok(())
}

#[tokio::test]
async fn refuses_requests_that_did_not_come_through_the_host() -> TestResult {
    let running = Running::start().await?;
    let direct = running
        .http
        .get(format!("{}/feedback", running.extension_url))
        .bearer_auth("not-a-token")
        .send()
        .await?;
    assert_eq!(direct.status(), StatusCode::UNAUTHORIZED);
    let health = running
        .http
        .get(format!("{}/healthz", running.extension_url))
        .send()
        .await?;
    assert_eq!(health.status(), StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn refuses_webhooks_signed_with_another_secret() -> TestResult {
    let running = Running::start().await?;
    running
        .host
        .set_webhook_secret("not-the-installation-secret");
    assert_eq!(
        running.publish_lab(LAB, "Forged").await?,
        StatusCode::UNAUTHORIZED
    );
    assert!(
        running
            .get("/feedback")
            .await?
            .contains("No labs to rate yet")
    );
    Ok(())
}
