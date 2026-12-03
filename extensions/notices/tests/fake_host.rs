use std::error::Error;
use std::sync::Arc;

use reqwest::StatusCode;
use studio_extension::extension::{Extension, routes};
use studio_extension::fake_host::FakeHost;
use studio_extension::token::Persona;
use tokio::net::TcpListener;

type TestResult = Result<(), Box<dyn Error>>;

struct Running {
    host: FakeHost,
    http: reqwest::Client,
}

impl Running {
    async fn start(persona: Persona) -> Result<Self, Box<dyn Error>> {
        let manifest = notices::manifest()?;
        let host = FakeHost::start(manifest.clone(), 0, persona).await?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        host.set_base_url(&format!("http://{}", listener.local_addr()?));
        let extension = Arc::new(Extension::new(
            manifest.clone(),
            host.url(),
            host.installation_token(),
            &host.webhook_secret(),
        )?);
        tokio::spawn(async move {
            axum::serve(
                listener,
                routes(&manifest, Some(notices::router(extension))),
            )
            .await
        });
        Ok(Self {
            host,
            http: reqwest::Client::new(),
        })
    }

    fn page(&self, path: &str) -> String {
        format!("{}/api/ext/notices{path}", self.host.url())
    }

    async fn board(&self) -> Result<String, Box<dyn Error>> {
        let response = self.http.get(self.page("/notices")).send().await?;
        assert_eq!(response.status(), StatusCode::OK);
        Ok(response.text().await?)
    }

    async fn send(&self, path: &str, form: &[(&str, &str)]) -> Result<String, Box<dyn Error>> {
        let response = self.http.post(self.page(path)).form(form).send().await?;
        assert_eq!(response.status(), StatusCode::OK);
        Ok(response.text().await?)
    }
}

#[tokio::test]
async fn a_posted_notice_appears_on_the_board_and_is_announced() -> TestResult {
    let running = Running::start(Persona::Faculty).await?;
    assert!(
        running
            .board()
            .await?
            .contains("No notices right now. Write one above and post it.")
    );

    let answer = running
        .send(
            "/notices",
            &[("text", "Lab 3 moves to Friday."), ("show_for", "7")],
        )
        .await?;
    assert!(answer.contains("Your notice is posted."));
    assert!(answer.contains("<p class=\"text\">Lab 3 moves to Friday.</p>"));
    assert!(answer.contains("Posted by Asha Rao"));

    let published = running.host.published();
    assert_eq!(published.len(), 1);
    assert_eq!(published[0].event_type, notices::POSTED);
    assert_eq!(published[0].data["text"], "Lab 3 moves to Friday.");
    Ok(())
}

#[tokio::test]
async fn the_poster_removes_a_notice() -> TestResult {
    let running = Running::start(Persona::Faculty).await?;
    let posted = running
        .send("/notices", &[("text", "Wrong room"), ("show_for", "never")])
        .await?;
    assert!(posted.contains("shown until it is removed"));
    let id = posted
        .split("name=\"notice\" value=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .ok_or("the board offers no Remove button")?;
    let answer = running.send("/remove", &[("notice", id)]).await?;
    assert!(answer.contains("The notice is removed."));
    assert!(!answer.contains("Wrong room"));
    Ok(())
}

#[tokio::test]
async fn explains_an_empty_notice() -> TestResult {
    let running = Running::start(Persona::Faculty).await?;
    let answer = running
        .send("/notices", &[("text", "  "), ("show_for", "7")])
        .await?;
    assert!(answer.contains("role=\"alert\">Write the notice first"));
    assert_eq!(running.host.published().len(), 0);
    Ok(())
}

#[tokio::test]
async fn the_daily_clean_up_keeps_current_notices() -> TestResult {
    let running = Running::start(Persona::Faculty).await?;
    running
        .send("/notices", &[("text", "Quiz on Monday"), ("show_for", "1")])
        .await?;
    assert_eq!(
        running.host.trigger("remove_expired").await?,
        StatusCode::OK
    );
    assert!(running.board().await?.contains("Quiz on Monday"));
    Ok(())
}

#[tokio::test]
async fn refuses_a_schedule_signed_with_another_secret() -> TestResult {
    let running = Running::start(Persona::Faculty).await?;
    running
        .host
        .set_webhook_secret("not-the-installation-secret");
    assert_eq!(
        running.host.trigger("remove_expired").await?,
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}
