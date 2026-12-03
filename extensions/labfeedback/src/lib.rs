#![forbid(unsafe_code)]

mod feedback;
mod pages;
mod store;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{FromRef, Query, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use studio_extension::extension::{Caller, Extension};
use studio_extension::manifest::Manifest;
use studio_extension::page::{Tone, document, message};
use studio_extension::webhook::Delivery;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::Mutex;

use crate::feedback::{FeedbackError, Lab};
use crate::pages::{Rated, Results};
use crate::store::StoreError;

pub const MANIFEST: &str = include_str!("../plugin.json");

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
        .route("/feedback", get(feedback_page).post(give_feedback))
        .route("/results", get(results_page))
        .route("/events/labs-published", post(lab_published))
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
        eprintln!("labfeedback could not reach the studio: {}", self.0);
        let body = format!(
            "<h1>Lab feedback</h1>{}",
            message(
                Tone::Problem,
                "Lab feedback cannot reach the studio right now. Wait a minute, then reload the page."
            )
        );
        (
            StatusCode::SERVICE_UNAVAILABLE,
            document("Lab feedback", &body),
        )
            .into_response()
    }
}

#[derive(Deserialize)]
struct FeedbackForm {
    lab: String,
    rating: Option<String>,
    #[serde(default)]
    comment: String,
}

#[derive(Deserialize)]
struct ResultsQuery {
    names: Option<String>,
}

async fn feedback_page(
    State(app): State<App>,
    Caller(caller): Caller,
) -> Result<Html<String>, Unavailable> {
    app.feedback_page(&caller.user_id, None).await
}

async fn give_feedback(
    State(app): State<App>,
    Caller(caller): Caller,
    Form(form): Form<FeedbackForm>,
) -> Result<Html<String>, Unavailable> {
    let outcome = match app
        .give(&caller.user_id, &form, OffsetDateTime::now_utc())
        .await?
    {
        Ok(lab) => (
            Tone::Done,
            format!("Thank you. Your feedback on {} is saved.", lab.title),
        ),
        Err(problem) => (Tone::Problem, problem.to_string()),
    };
    app.feedback_page(&caller.user_id, Some(outcome)).await
}

async fn results_page(
    State(app): State<App>,
    Caller(_): Caller,
    Query(query): Query<ResultsQuery>,
) -> Result<Html<String>, Unavailable> {
    let host = app.extension.host();
    let mut results = Vec::new();
    for lab in store::labs(host).await? {
        let responses = store::feedback(host, &lab.id).await?;
        results.push(Results { lab, responses });
    }
    let names = if query.names.as_deref() == Some("shown") {
        Some(app.names(&results).await)
    } else {
        None
    };
    Ok(pages::results(&results, names.as_ref()))
}

async fn lab_published(
    State(app): State<App>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    app.extension
        .receive(uri.path(), &headers, &body, |delivery| {
            app.remember(delivery)
        })
        .await
}

impl App {
    async fn feedback_page(
        &self,
        person: &str,
        outcome: Option<(Tone, String)>,
    ) -> Result<Html<String>, Unavailable> {
        let host = self.extension.host();
        let mut labs = Vec::new();
        for lab in store::labs(host).await? {
            let mine = store::feedback(host, &lab.id)
                .await?
                .into_iter()
                .find(|feedback| feedback.person == person);
            labs.push(Rated { lab, mine });
        }
        Ok(pages::feedback(&labs, outcome))
    }

    async fn give(
        &self,
        person: &str,
        form: &FeedbackForm,
        now: OffsetDateTime,
    ) -> Result<Result<Lab, FeedbackError>, StoreError> {
        let host = self.extension.host();
        let _write = self.writes.lock().await;
        let labs = store::labs(host).await?;
        let (lab, given) = match feedback::check(
            &labs,
            person,
            &form.lab,
            form.rating.as_deref(),
            &form.comment,
            now,
        ) {
            Ok(checked) => checked,
            Err(problem) => return Ok(Err(problem)),
        };
        let mut responses = store::feedback(host, &lab.id).await?;
        feedback::give(&mut responses, given);
        store::save_feedback(host, &lab.id, &responses).await?;
        Ok(Ok(lab))
    }

    async fn remember(&self, delivery: Delivery) -> Result<(), StoreError> {
        let Some(lab) = published_lab(&delivery) else {
            eprintln!(
                "labfeedback ignored {} because it names no lab",
                delivery.id
            );
            return Ok(());
        };
        let host = self.extension.host();
        let _write = self.writes.lock().await;
        let mut labs = store::labs(host).await?;
        feedback::record_lab(&mut labs, lab);
        store::save_labs(host, &labs).await
    }

    async fn names(&self, results: &[Results]) -> BTreeMap<String, String> {
        let mut names = HashMap::new();
        for feedback in results.iter().flat_map(|result| &result.responses) {
            if feedback.comment.is_empty() || names.contains_key(&feedback.person) {
                continue;
            }
            if let Ok(person) = self.extension.host().get_user(&feedback.person).await {
                names.insert(feedback.person.clone(), person.display_name);
            }
        }
        names.into_iter().collect()
    }
}

fn published_lab(delivery: &Delivery) -> Option<Lab> {
    let text = |name: &str| delivery.data.get(name).and_then(serde_json::Value::as_str);
    Some(Lab {
        id: text("lab_id")?.to_owned(),
        title: text("title")?.to_owned(),
        published_at: OffsetDateTime::parse(&delivery.occurred_at, &Rfc3339).ok()?,
    })
}
