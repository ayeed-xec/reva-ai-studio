#![forbid(unsafe_code)]

mod hours;
mod pages;
mod store;

use std::sync::Arc;

use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use studio_extension::extension::{Caller, Extension};
use studio_extension::manifest::Manifest;
use studio_extension::page::{Tone, document, message};
use studio_extension::token::{Persona, RequestContext};
use time::{OffsetDateTime, UtcOffset};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::hours::{HoursError, Person, Plan, Session};
use crate::pages::{Defaults, Viewer};
use crate::store::StoreError;

pub const MANIFEST: &str = include_str!("../plugin.json");

#[derive(Clone)]
pub struct App {
    extension: Arc<Extension>,
    offset: UtcOffset,
    writes: Arc<Mutex<()>>,
}

impl FromRef<App> for Arc<Extension> {
    fn from_ref(app: &App) -> Self {
        Arc::clone(&app.extension)
    }
}

pub fn manifest() -> Result<Manifest, serde_json::Error> {
    serde_json::from_str(MANIFEST)
}

pub fn router(extension: Arc<Extension>, offset: UtcOffset) -> Router {
    Router::new()
        .route("/officehours", get(booking_page))
        .route("/myhours", get(hosting_page))
        .route("/book", post(book))
        .route("/cancel", post(cancel))
        .route("/publish", post(publish))
        .route("/withdraw", post(withdraw))
        .with_state(App {
            extension,
            offset,
            writes: Arc::new(Mutex::new(())),
        })
}

pub struct Unavailable(StoreError);

impl From<StoreError> for Unavailable {
    fn from(error: StoreError) -> Self {
        Self(error)
    }
}

impl IntoResponse for Unavailable {
    fn into_response(self) -> Response {
        eprintln!("officehours could not reach the studio: {}", self.0);
        let body = format!(
            "<h1>Office hours</h1>{}",
            message(
                Tone::Problem,
                "Office hours cannot reach the studio right now. Wait a minute, then reload the page."
            )
        );
        (
            StatusCode::SERVICE_UNAVAILABLE,
            document("Office hours", &body),
        )
            .into_response()
    }
}

#[derive(Deserialize)]
struct BookForm {
    session: String,
    spot: Option<String>,
}

#[derive(Deserialize)]
struct SessionForm {
    session: String,
}

#[derive(Deserialize)]
struct PublishForm {
    #[serde(default)]
    date: String,
    #[serde(default)]
    starts: String,
    #[serde(default)]
    ends: String,
    #[serde(default)]
    place: String,
}

type Outcome = Option<(Tone, String)>;

fn outcome<T>(result: Result<T, HoursError>, done: impl FnOnce(T) -> String) -> (Tone, String) {
    match result {
        Ok(value) => (Tone::Done, done(value)),
        Err(problem) => (Tone::Problem, problem.to_string()),
    }
}

async fn booking_page(
    State(app): State<App>,
    Caller(caller): Caller,
) -> Result<Html<String>, Unavailable> {
    app.booking_page(&caller, None).await
}

async fn hosting_page(
    State(app): State<App>,
    Caller(caller): Caller,
) -> Result<Html<String>, Unavailable> {
    app.hosting_page(&caller, None).await
}

async fn book(
    State(app): State<App>,
    Caller(caller): Caller,
    Form(form): Form<BookForm>,
) -> Result<Html<String>, Unavailable> {
    let name = app
        .extension
        .host()
        .get_user(&caller.user_id)
        .await
        .map_err(StoreError::from)?
        .display_name;
    let student = Person {
        id: &caller.user_id,
        name: &name,
    };
    let spot = form
        .spot
        .as_deref()
        .and_then(|spot| spot.parse::<u8>().ok());
    let booked = app
        .change(|sessions, now| hours::book(sessions, &form.session, spot, &student, now))
        .await?;
    let viewer = app.viewer(&caller);
    let result = outcome(booked, |at| {
        format!(
            "You are booked for {}. Cancel here if your plans change.",
            viewer.moment(at)
        )
    });
    app.booking_page(&caller, Some(result)).await
}

async fn cancel(
    State(app): State<App>,
    Caller(caller): Caller,
    Form(form): Form<SessionForm>,
) -> Result<Html<String>, Unavailable> {
    let cancelled = app
        .change(|sessions, _| hours::cancel(sessions, &form.session, &caller.user_id))
        .await?;
    let result = outcome(cancelled, |()| {
        "Your booking is cancelled. The time is free for others now.".to_owned()
    });
    app.booking_page(&caller, Some(result)).await
}

async fn publish(
    State(app): State<App>,
    Caller(caller): Caller,
    Form(form): Form<PublishForm>,
) -> Result<Html<String>, Unavailable> {
    let name = app
        .extension
        .host()
        .get_user(&caller.user_id)
        .await
        .map_err(StoreError::from)?
        .display_name;
    let plan = Plan {
        date: &form.date,
        starts: &form.starts,
        ends: &form.ends,
        place: &form.place,
    };
    let host = Person {
        id: &caller.user_id,
        name: &name,
    };
    let published = app
        .change(|sessions, now| {
            let session =
                hours::publish(&plan, &host, Uuid::new_v4().to_string(), app.offset, now)?;
            hours::add(sessions, session.clone(), now);
            Ok(session)
        })
        .await?;
    let viewer = app.viewer(&caller);
    let result = outcome(published, |session| {
        format!(
            "Published for {} to {}. Students can book times now.",
            viewer.moment(session.starts_at),
            viewer.clock(session.ends_at())
        )
    });
    app.hosting_page(&caller, Some(result)).await
}

async fn withdraw(
    State(app): State<App>,
    Caller(caller): Caller,
    Form(form): Form<SessionForm>,
) -> Result<Html<String>, Unavailable> {
    let is_admin = caller.persona == Persona::Admin;
    let withdrawn = app
        .change(|sessions, _| hours::withdraw(sessions, &form.session, &caller.user_id, is_admin))
        .await?;
    let result = outcome(withdrawn, |_| {
        "These office hours are removed. Students no longer see them.".to_owned()
    });
    app.hosting_page(&caller, Some(result)).await
}

impl App {
    fn viewer<'a>(&self, caller: &'a RequestContext) -> Viewer<'a> {
        Viewer {
            id: &caller.user_id,
            is_admin: caller.persona == Persona::Admin,
            offset: self.offset,
            now: OffsetDateTime::now_utc(),
        }
    }

    async fn upcoming(&self) -> Result<Vec<Session>, StoreError> {
        let mut sessions = store::sessions(self.extension.host()).await?;
        hours::prune(&mut sessions, OffsetDateTime::now_utc());
        Ok(sessions)
    }

    async fn booking_page(
        &self,
        caller: &RequestContext,
        outcome: Outcome,
    ) -> Result<Html<String>, Unavailable> {
        let sessions = self.upcoming().await?;
        Ok(pages::booking(&self.viewer(caller), &sessions, outcome))
    }

    async fn hosting_page(
        &self,
        caller: &RequestContext,
        outcome: Outcome,
    ) -> Result<Html<String>, Unavailable> {
        let sessions = self.upcoming().await?;
        let defaults = Defaults::next_hour(OffsetDateTime::now_utc(), self.offset);
        Ok(pages::hosting(
            &self.viewer(caller),
            &sessions,
            &defaults,
            outcome,
        ))
    }

    async fn change<T>(
        &self,
        apply: impl FnOnce(&mut Vec<Session>, OffsetDateTime) -> Result<T, HoursError>,
    ) -> Result<Result<T, HoursError>, StoreError> {
        let host = self.extension.host();
        let now = OffsetDateTime::now_utc();
        let _write = self.writes.lock().await;
        let mut sessions = store::sessions(host).await?;
        hours::prune(&mut sessions, now);
        let changed = apply(&mut sessions, now);
        if changed.is_ok() {
            store::save_sessions(host, &sessions).await?;
        }
        Ok(changed)
    }
}
