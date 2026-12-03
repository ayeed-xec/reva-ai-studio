use std::error::Error;
use std::sync::Arc;

use reqwest::StatusCode;
use studio_extension::extension::{Extension, routes};
use studio_extension::fake_host::FakeHost;
use studio_extension::token::Persona;
use time::macros::format_description;
use time::{Duration, OffsetDateTime, UtcOffset};
use tokio::net::TcpListener;

type TestResult = Result<(), Box<dyn Error>>;

struct Running {
    host: FakeHost,
    http: reqwest::Client,
}

impl Running {
    async fn start() -> Result<Self, Box<dyn Error>> {
        let manifest = officehours::manifest()?;
        let host = FakeHost::start(manifest.clone(), 0, Persona::Faculty).await?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        host.set_base_url(&format!("http://{}", listener.local_addr()?));
        let extension = Arc::new(Extension::new(
            manifest.clone(),
            host.url(),
            host.installation_token(),
            &host.webhook_secret(),
        )?);
        let router = routes(
            &manifest,
            Some(officehours::router(extension, UtcOffset::UTC)),
        );
        tokio::spawn(async move { axum::serve(listener, router).await });
        Ok(Self {
            host,
            http: reqwest::Client::new(),
        })
    }

    fn page(&self, path: &str) -> String {
        format!("{}/api/ext/officehours{path}", self.host.url())
    }

    async fn get(&self, path: &str) -> Result<String, Box<dyn Error>> {
        let response = self.http.get(self.page(path)).send().await?;
        assert_eq!(response.status(), StatusCode::OK);
        Ok(response.text().await?)
    }

    async fn send(&self, path: &str, form: &[(&str, &str)]) -> Result<String, Box<dyn Error>> {
        let response = self.http.post(self.page(path)).form(form).send().await?;
        assert_eq!(response.status(), StatusCode::OK);
        Ok(response.text().await?)
    }

    async fn publish_tomorrow(&self) -> Result<String, Box<dyn Error>> {
        let tomorrow = (OffsetDateTime::now_utc() + Duration::days(1))
            .format(format_description!("[year]-[month]-[day]"))?;
        self.send(
            "/publish",
            &[
                ("date", tomorrow.as_str()),
                ("starts", "14:00"),
                ("ends", "15:00"),
                ("place", "Room 204"),
            ],
        )
        .await
    }
}

fn session_id(page: &str) -> Result<String, Box<dyn Error>> {
    Ok(page
        .split("name=\"session\" value=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .ok_or("the page offers no session")?
        .to_owned())
}

#[tokio::test]
async fn faculty_publish_hours_and_see_who_booked() -> TestResult {
    let running = Running::start().await?;
    assert!(
        running
            .get("/officehours")
            .await?
            .contains("No office hours are published yet.")
    );
    assert!(
        running
            .get("/myhours")
            .await?
            .contains("You have not published any upcoming office hours.")
    );

    let published = running.publish_tomorrow().await?;
    assert!(published.contains("Students can book times now."));
    assert!(published.contains("<td class=\"number\">14:45</td><td>Free</td>"));

    let offered = running.get("/officehours").await?;
    assert!(offered.contains("Asha Rao, "));
    assert!(offered.contains("<option value=\"1\">14:15 to 14:30</option>"));

    let session = session_id(&offered)?;
    let booked = running
        .send("/book", &[("session", &session), ("spot", "1")])
        .await?;
    assert!(booked.contains("You are booked for"));
    assert!(booked.contains("at 14:15"));

    let attendance = running.get("/myhours").await?;
    assert!(attendance.contains("<td class=\"number\">14:15</td><td>Asha Rao</td>"));
    Ok(())
}

#[tokio::test]
async fn a_second_booking_in_the_same_hours_is_refused() -> TestResult {
    let running = Running::start().await?;
    let session = session_id(&running.publish_tomorrow().await?)?;
    running
        .send("/book", &[("session", &session), ("spot", "0")])
        .await?;
    let again = running
        .send("/book", &[("session", &session), ("spot", "2")])
        .await?;
    assert!(again.contains("role=\"alert\">You already have a time in these office hours."));
    Ok(())
}

#[tokio::test]
async fn a_cancelled_booking_frees_the_time() -> TestResult {
    let running = Running::start().await?;
    let session = session_id(&running.publish_tomorrow().await?)?;
    running
        .send("/book", &[("session", &session), ("spot", "3")])
        .await?;
    let cancelled = running.send("/cancel", &[("session", &session)]).await?;
    assert!(cancelled.contains("Your booking is cancelled."));
    assert!(cancelled.contains("<option value=\"3\">14:45 to 15:00</option>"));
    Ok(())
}

#[tokio::test]
async fn removed_hours_disappear_for_students() -> TestResult {
    let running = Running::start().await?;
    let session = session_id(&running.publish_tomorrow().await?)?;
    let removed = running.send("/withdraw", &[("session", &session)]).await?;
    assert!(removed.contains("These office hours are removed."));
    let late = running
        .send("/book", &[("session", &session), ("spot", "0")])
        .await?;
    assert!(late.contains("These office hours were removed."));
    Ok(())
}

#[tokio::test]
async fn explains_hours_that_end_before_they_start() -> TestResult {
    let running = Running::start().await?;
    let answer = running
        .send(
            "/publish",
            &[
                ("date", "2030-01-10"),
                ("starts", "15:00"),
                ("ends", "14:00"),
                ("place", "Room 204"),
            ],
        )
        .await?;
    assert!(
        answer.contains(
            "role=\"alert\">The end time must be at least 15 minutes after the start time."
        )
    );
    Ok(())
}
