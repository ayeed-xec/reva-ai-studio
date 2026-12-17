use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::extract::{FromRef, FromRequestParts, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{MethodRouter, get, post};
use axum::{Extension, Json};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use studio_plugin::Scope;
use time::{Duration, OffsetDateTime};
use tokio::sync::watch;
use tracing::error;
use uuid::Uuid;

use crate::audit;
use crate::error::AuthError;
use crate::oidc::{CALLBACK_PATH, OidcError};
use crate::secret::SecretString;
use crate::service::{self, OidcSignIn, ProviderCallback};
use crate::session::{
    NewSession, Principal, SESSION_COOKIE, SESSION_LIFETIME, SIGN_IN_COOKIE, SIGN_IN_LIFETIME,
    SessionToken, SignedIn,
};
use crate::throttle::SignInThrottle;
use crate::trial::{self, TRIAL_PATH, Trial};
use crate::user::UserId;

pub const OIDC_START_PATH: &str = "/api/auth/oidc/start";
pub const LOCAL_SIGN_IN_PATH: &str = "/api/auth/local/sign-in";
pub const SIGN_OUT_PATH: &str = "/api/auth/sign-out";
pub const CURRENT_USER_PATH: &str = "/api/auth/me";
pub const SIGN_IN_METHOD_PATH: &str = "/api/auth/sign-in-method";
const REQUEST_ID_HEADER: &str = "x-request-id";
const CLIENT_ADDRESS_HEADER: &str = "x-real-ip";

#[derive(Clone)]
pub struct AuthState {
    pub(crate) pool: PgPool,
    method: Arc<watch::Sender<SignInMethod>>,
    pub(crate) trial: Arc<watch::Sender<Option<Trial>>>,
    emergency_admin: Option<Arc<str>>,
    also_admitted: Arc<[String]>,
    throttle: SignInThrottle,
}

#[derive(Clone)]
pub enum SignInMethod {
    Oidc(Arc<OidcSignIn>),
    Local,
    EmergencyOnly,
}

impl AuthState {
    #[must_use]
    pub fn new(pool: PgPool, method: SignInMethod) -> Self {
        Self {
            pool,
            method: Arc::new(watch::channel(method).0),
            trial: Arc::new(watch::channel(None).0),
            emergency_admin: None,
            also_admitted: Arc::default(),
            throttle: SignInThrottle::default(),
        }
    }

    #[must_use]
    pub fn with_emergency_admin(mut self, username: &str) -> Self {
        self.emergency_admin = Some(username.into());
        self
    }

    #[must_use]
    pub fn also_admitting(mut self, usernames: &[String]) -> Self {
        self.also_admitted = usernames.into();
        self
    }

    pub fn method(&self) -> SignInMethod {
        self.method.borrow().clone()
    }

    pub fn switch_to(&self, method: SignInMethod) {
        self.method.send_replace(method);
        self.trial.send_replace(None);
    }

    fn admits_local(&self, username: &str) -> bool {
        match self.method() {
            SignInMethod::Local => true,
            SignInMethod::Oidc(_) | SignInMethod::EmergencyOnly => {
                self.emergency_admin.as_deref() == Some(username)
                    || self
                        .also_admitted
                        .iter()
                        .any(|admitted| admitted == username)
            }
        }
    }
}

pub fn routes(state: AuthState) -> Vec<(&'static str, MethodRouter)> {
    vec![
        (
            OIDC_START_PATH,
            get(start_oidc_sign_in).with_state(state.clone()),
        ),
        (
            CALLBACK_PATH,
            get(finish_oidc_sign_in).with_state(state.clone()),
        ),
        (TRIAL_PATH, get(trial::start).with_state(state.clone())),
        (
            LOCAL_SIGN_IN_PATH,
            post(sign_in_local).with_state(state.clone()),
        ),
        (
            SIGN_IN_METHOD_PATH,
            get(sign_in_method).with_state(state.clone()),
        ),
        (SIGN_OUT_PATH, post(sign_out).with_state(state.clone())),
        (CURRENT_USER_PATH, get(current_user).with_state(state)),
    ]
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum MethodName {
    Oidc,
    Local,
    #[serde(rename = "emergency_only")]
    EmergencyOnly,
}

#[derive(Serialize)]
struct SignInMethodResponse {
    method: MethodName,
    emergency: bool,
}

async fn sign_in_method(State(state): State<AuthState>) -> Json<SignInMethodResponse> {
    let method = match state.method() {
        SignInMethod::Oidc(_) => MethodName::Oidc,
        SignInMethod::Local => MethodName::Local,
        SignInMethod::EmergencyOnly => MethodName::EmergencyOnly,
    };
    Json(SignInMethodResponse {
        method,
        emergency: !matches!(method, MethodName::Local) && state.emergency_admin.is_some(),
    })
}

#[derive(Deserialize)]
pub(crate) struct CallbackQuery {
    pub(crate) code: Option<String>,
    pub(crate) state: Option<String>,
    pub(crate) error: Option<String>,
}

#[derive(Deserialize)]
struct LocalSignIn {
    username: String,
    password: SecretString,
}

#[derive(Serialize)]
struct CurrentUser {
    id: UserId,
    display_name: String,
    roles: Vec<String>,
    permissions: BTreeSet<String>,
    everywhere: BTreeSet<String>,
    labs: Vec<PlaceRights>,
    batches: Vec<PlaceRights>,
}

#[derive(Serialize)]
struct PlaceRights {
    id: Uuid,
    permissions: BTreeSet<String>,
}

async fn start_oidc_sign_in(
    State(state): State<AuthState>,
    jar: CookieJar,
) -> Result<(CookieJar, Redirect), SignInFailed> {
    let SignInMethod::Oidc(sign_in) = state.method() else {
        return Err(AuthError::SingleSignOnOff.into());
    };
    let redirect =
        service::begin_oidc_sign_in(&state.pool, &sign_in, OffsetDateTime::now_utc()).await?;
    Ok((
        sign_in_cookie(jar, redirect.state),
        Redirect::to(redirect.url.as_str()),
    ))
}

pub(crate) fn sign_in_cookie(jar: CookieJar, state: String) -> CookieJar {
    jar.add(private_cookie(SIGN_IN_COOKIE, state, SIGN_IN_LIFETIME))
}

pub(crate) fn without_sign_in_cookie(jar: CookieJar) -> CookieJar {
    jar.remove(removal_cookie(SIGN_IN_COOKIE))
}

async fn finish_oidc_sign_in(
    State(state): State<AuthState>,
    jar: CookieJar,
    headers: HeaderMap,
    Query(query): Query<CallbackQuery>,
) -> Result<Response, SignInFailed> {
    if let Some(trial) = query
        .state
        .as_deref()
        .and_then(|returned| state.trial_for(returned))
    {
        return Ok(
            trial::finish(&state, trial, jar, query, request_id(&headers))
                .await
                .into_response(),
        );
    }
    if let Some(error) = query.error {
        return Err(AuthError::ProviderDeclined(error).into());
    }
    let SignInMethod::Oidc(sign_in) = state.method() else {
        return Err(AuthError::SingleSignOnOff.into());
    };
    let (Some(code), Some(returned_state)) = (query.code, query.state) else {
        return Err(AuthError::SignInMismatch.into());
    };
    let callback = ProviderCallback {
        browser_state: jar.get(SIGN_IN_COOKIE).map(Cookie::value),
        returned_state: &returned_state,
        code: &code,
        request_id: headers
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default(),
    };
    let session = service::finish_oidc_sign_in(
        &state.pool,
        &sign_in,
        &state.also_admitted,
        callback,
        OffsetDateTime::now_utc(),
    )
    .await?;
    Ok((
        Extension(SignedIn(session.user_id)),
        without_sign_in_cookie(jar).add(session_cookie(&session)),
        Redirect::to("/"),
    )
        .into_response())
}

async fn sign_in_local(
    State(state): State<AuthState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(request): Json<LocalSignIn>,
) -> Result<(Extension<SignedIn>, CookieJar, StatusCode), AuthError> {
    let now = OffsetDateTime::now_utc();
    let attempt = throttle_key(&request.username, &headers);
    if state.throttle.is_locked(&attempt, now) {
        return Err(AuthError::TooManyAttempts);
    }
    if !state.admits_local(&request.username) {
        let refused = service::refuse_local(request.password).await?;
        state.throttle.record_failure(&attempt, now);
        return Err(refused);
    }
    let session =
        match service::sign_in_local(&state.pool, &request.username, request.password, now).await {
            Err(AuthError::WrongCredentials) => {
                state.throttle.record_failure(&attempt, now);
                return Err(AuthError::WrongCredentials);
            }
            signed_in => signed_in?,
        };
    state.throttle.record_success(&attempt);
    if !matches!(state.method(), SignInMethod::Local) {
        audit_emergency_sign_in(&state, &request.username, &headers, &session, now).await?;
    }
    Ok((
        Extension(SignedIn(session.user_id)),
        jar.add(session_cookie(&session)),
        StatusCode::NO_CONTENT,
    ))
}

fn throttle_key(username: &str, headers: &HeaderMap) -> String {
    let address = headers
        .get(CLIENT_ADDRESS_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .unwrap_or_default();
    format!("{username}\n{address}")
}

fn request_id(headers: &HeaderMap) -> &str {
    headers
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

async fn audit_emergency_sign_in(
    state: &AuthState,
    username: &str,
    headers: &HeaderMap,
    session: &NewSession,
    now: OffsetDateTime,
) -> Result<(), AuthError> {
    let actor = service::local_account(&state.pool, username).await?;
    tracing::warn!(%username, "an account signed in with a password while single sign-on is on or has failed to start");
    let event = audit::SignInEvent {
        request_id: request_id(headers),
        actor,
        method: "POST",
        path: audit::EMERGENCY_SIGN_IN,
        status: StatusCode::NO_CONTENT.as_u16(),
    };
    if let Err(error) = audit::record(&state.pool, &event, now).await {
        service::sign_out(&state.pool, &session.token).await?;
        return Err(error.into());
    }
    Ok(())
}

async fn sign_out(
    State(state): State<AuthState>,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode), AuthError> {
    if let Some(cookie) = jar.get(SESSION_COOKIE) {
        service::sign_out(&state.pool, &SessionToken::from_cookie(cookie.value())).await?;
    }
    Ok((
        jar.remove(removal_cookie(SESSION_COOKIE)),
        StatusCode::NO_CONTENT,
    ))
}

async fn current_user(principal: Principal) -> Json<CurrentUser> {
    let everywhere: BTreeSet<String> = principal
        .grants
        .iter()
        .filter(|grant| grant.scope.is_none())
        .map(|grant| grant.permission.clone())
        .collect();
    let mut labs: BTreeMap<Uuid, BTreeSet<String>> = BTreeMap::new();
    let mut batches: BTreeMap<Uuid, BTreeSet<String>> = BTreeMap::new();
    for grant in &principal.grants {
        if everywhere.contains(&grant.permission) {
            continue;
        }
        let place = match grant.scope {
            Some(Scope::Lab(id)) => labs.entry(id),
            Some(Scope::Batch(id)) => batches.entry(id),
            None => continue,
        };
        place.or_default().insert(grant.permission.clone());
    }
    Json(CurrentUser {
        id: principal.user_id,
        permissions: principal
            .grants
            .into_iter()
            .map(|grant| grant.permission)
            .collect(),
        display_name: principal.display_name,
        roles: principal.roles,
        everywhere,
        labs: places(labs),
        batches: places(batches),
    })
}

fn places(rights: BTreeMap<Uuid, BTreeSet<String>>) -> Vec<PlaceRights> {
    rights
        .into_iter()
        .map(|(id, permissions)| PlaceRights { id, permissions })
        .collect()
}

impl<S> FromRequestParts<S> for Principal
where
    AuthState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AuthError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        if let Some(principal) = parts.extensions.get::<Principal>() {
            return Ok(principal.clone());
        }
        let state = AuthState::from_ref(state);
        let jar = CookieJar::from_headers(&parts.headers);
        let cookie = jar.get(SESSION_COOKIE).ok_or(AuthError::NotSignedIn)?;
        service::principal(
            &state.pool,
            &SessionToken::from_cookie(cookie.value()),
            OffsetDateTime::now_utc(),
        )
        .await?
        .ok_or(AuthError::NotSignedIn)
    }
}

fn session_cookie(session: &NewSession) -> Cookie<'static> {
    private_cookie(
        SESSION_COOKIE,
        session.token.as_str().to_owned(),
        SESSION_LIFETIME,
    )
}

fn private_cookie(name: &'static str, value: String, lifetime: Duration) -> Cookie<'static> {
    Cookie::build((name, value))
        .path("/")
        .secure(true)
        .http_only(true)
        .same_site(SameSite::Lax)
        .max_age(lifetime)
        .build()
}

fn removal_cookie(name: &'static str) -> Cookie<'static> {
    Cookie::build(name)
        .path("/")
        .secure(true)
        .http_only(true)
        .same_site(SameSite::Lax)
        .build()
}

impl AuthError {
    fn answer(&self) -> (StatusCode, String) {
        let status = match self {
            Self::AccessRefused(_) | Self::Disabled => StatusCode::FORBIDDEN,
            Self::WrongCredentials | Self::NotSignedIn => StatusCode::UNAUTHORIZED,
            Self::SignInExpired
            | Self::SignInMismatch
            | Self::ProviderDeclined(_)
            | Self::SingleSignOnOff
            | Self::NoTrial => StatusCode::BAD_REQUEST,
            Self::Provider(OidcError::IdToken(_) | OidcError::CodeRefused { .. }) => {
                StatusCode::BAD_GATEWAY
            }
            Self::PasswordTooShort(_) | Self::BlankField(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::UsernameTaken(_) => StatusCode::CONFLICT,
            Self::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
            Self::Provider(_)
            | Self::Database(_)
            | Self::Audit(_)
            | Self::Roles(_)
            | Self::Randomness(_)
            | Self::PasswordHash(_)
            | Self::HashingTask(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let message = if status.is_server_error() && status != StatusCode::BAD_GATEWAY {
            error!(error = %self, "sign-in failed inside the server");
            "Sign-in is not working on the server right now. Try again in a few minutes; if it keeps failing, tell the REVA AI Studio administrators.".to_owned()
        } else {
            self.to_string()
        };
        (status, message)
    }
}

impl IntoResponse for AuthError {
    fn into_response(self) -> Response {
        let (status, message) = self.answer();
        (status, Json(json!({ "error": message }))).into_response()
    }
}

pub struct SignInFailed(AuthError);

impl From<AuthError> for SignInFailed {
    fn from(error: AuthError) -> Self {
        Self(error)
    }
}

impl IntoResponse for SignInFailed {
    fn into_response(self) -> Response {
        let (status, message) = self.0.answer();
        let message = message
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let page = format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width\">\
             <title>Sign-in did not finish · REVA AI Studio</title></head>\
             <body style=\"font-family:sans-serif;max-width:32rem;margin:4rem auto;padding:0 1rem\">\
             <h1>Sign-in did not finish</h1><p>{message}</p>\
             <p><a href=\"/\">Go back to sign in</a></p></body></html>"
        );
        (status, Html(page)).into_response()
    }
}
