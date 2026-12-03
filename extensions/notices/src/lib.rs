#![forbid(unsafe_code)]

mod notice;
mod pages;
mod store;

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{FromRef, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use studio_extension::extension::{Caller, Extension};
use studio_extension::manifest::Manifest;
use studio_extension::page::{Tone, document, message};
use studio_extension::token::{Persona, RequestContext};
use studio_extension::webhook::Delivery;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::notice::{Draft, Notice, NoticeError, Poster};
use crate::pages::Viewer;
use crate::store::StoreError;

pub const MANIFEST: &str = include_str!("../plugin.json");
pub const POSTED: &str = "notices.posted";
const POST_PERMISSION: &str = "labs.publish";

#[derive(Clone)]
pub struct App {
    extension: Arc<Extension>,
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

pub fn router(extension: Arc<Extension>) -> Router {
    Router::new()
        .route("/notices", get(board).post(post_notice))
        .route("/remove", post(remove_notice))
        .route("/schedules/remove-expired", post(remove_expired))
        .with_state(App {
            extension,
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
        eprintln!("notices could not reach the studio: {}", self.0);
        let body = format!(
            "<h1>Notices</h1>{}",
            message(
                Tone::Problem,
                "Notices cannot reach the studio right now. Wait a minute, then reload the page."
            )
        );
        (StatusCode::SERVICE_UNAVAILABLE, document("Notices", &body)).into_response()
    }
}

#[derive(Deserialize)]
struct PostForm {
    #[serde(default)]
    text: String,
    #[serde(default)]
    show_for: String,
}

#[derive(Deserialize)]
struct RemoveForm {
    notice: String,
}

async fn board(
    State(app): State<App>,
    Caller(caller): Caller,
) -> Result<Html<String>, Unavailable> {
    app.board(&caller, None).await
}

async fn post_notice(
    State(app): State<App>,
    Caller(caller): Caller,
    Form(form): Form<PostForm>,
) -> Result<Html<String>, Unavailable> {
    let outcome = match app.post(&caller, &form, OffsetDateTime::now_utc()).await? {
        Ok(_) => (
            Tone::Done,
            "Your notice is posted. Everyone signed in can see it now.".to_owned(),
        ),
        Err(problem) => (Tone::Problem, problem.to_string()),
    };
    app.board(&caller, Some(outcome)).await
}

async fn remove_notice(
    State(app): State<App>,
    Caller(caller): Caller,
    Form(form): Form<RemoveForm>,
) -> Result<Html<String>, Unavailable> {
    let is_admin = caller.persona == Persona::Admin;
    let host = app.extension.host();
    let removed = {
        let _write = app.writes.lock().await;
        let mut notices = store::notices(host).await?;
        let removed = notice::remove(&mut notices, &form.notice, &caller.user_id, is_admin);
        if removed.is_ok() {
            store::save_notices(host, &notices).await?;
        }
        removed
    };
    let outcome = match removed {
        Ok(_) => (Tone::Done, "The notice is removed.".to_owned()),
        Err(problem) => (Tone::Problem, problem.to_string()),
    };
    app.board(&caller, Some(outcome)).await
}

async fn remove_expired(
    State(app): State<App>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    app.extension
        .receive(uri.path(), &headers, &body, |delivery| {
            app.clear_expired(delivery)
        })
        .await
}

impl App {
    async fn board(
        &self,
        caller: &RequestContext,
        outcome: Option<(Tone, String)>,
    ) -> Result<Html<String>, Unavailable> {
        let notices = store::notices(self.extension.host()).await?;
        let viewer = Viewer {
            id: &caller.user_id,
            can_post: caller.holds(POST_PERMISSION),
            is_admin: caller.persona == Persona::Admin,
        };
        let current = notice::current(&notices, OffsetDateTime::now_utc());
        Ok(pages::board(&viewer, &current, outcome))
    }

    async fn post(
        &self,
        caller: &RequestContext,
        form: &PostForm,
        now: OffsetDateTime,
    ) -> Result<Result<Notice, NoticeError>, StoreError> {
        let host = self.extension.host();
        let name = host.get_user(&caller.user_id).await?.display_name;
        let draft = Draft {
            text: &form.text,
            show_for: &form.show_for,
        };
        let poster = Poster {
            id: &caller.user_id,
            name: &name,
        };
        let composed = match notice::compose(&draft, &poster, Uuid::new_v4().to_string(), now) {
            Ok(composed) => composed,
            Err(problem) => return Ok(Err(problem)),
        };
        {
            let _write = self.writes.lock().await;
            let mut notices = store::notices(host).await?;
            notice::post(&mut notices, composed.clone());
            store::save_notices(host, &notices).await?;
        }
        if let Err(error) = host.publish_event(POSTED, posted_event(&composed)).await {
            eprintln!("notices could not announce notice {}: {error}", composed.id);
        }
        Ok(Ok(composed))
    }

    async fn clear_expired(&self, delivery: Delivery) -> Result<(), StoreError> {
        let host = self.extension.host();
        let now = OffsetDateTime::now_utc();
        let _write = self.writes.lock().await;
        let mut notices = store::notices(host).await?;
        let removed = notice::remove_expired(&mut notices, now);
        if removed > 0 {
            store::save_notices(host, &notices).await?;
        }
        println!(
            "notices removed {removed} expired notices for {}",
            delivery.id
        );
        Ok(())
    }
}

fn posted_event(notice: &Notice) -> Map<String, Value> {
    let mut data = Map::new();
    data.insert("notice_id".to_owned(), json!(notice.id));
    data.insert("text".to_owned(), json!(notice.text));
    data.insert(
        "expires_at".to_owned(),
        json!(notice.expires_at.and_then(|at| at.format(&Rfc3339).ok())),
    );
    data
}
