use std::sync::Arc;

use axum::extract::State;
use axum::response::Redirect;
use axum_extra::extract::cookie::{Cookie, CookieJar};
use serde::Serialize;
use time::OffsetDateTime;

use crate::error::AuthError;
use crate::http::{AuthState, CallbackQuery, sign_in_cookie, without_sign_in_cookie};
use crate::service::{self, OidcSignIn, ProviderCallback};
use crate::session::{Principal, SIGN_IN_COOKIE};
use crate::token::sha256;
use crate::user::UserId;

pub const TRIAL_PATH: &str = "/api/auth/oidc/trial";
const SETTINGS_PAGE: &str = "/admin/settings/sign-in";

pub struct Trial {
    sign_in: Arc<OidcSignIn>,
    revision: String,
    prepared_by: UserId,
    state_hash: Option<[u8; 32]>,
    outcome: Option<TrialOutcome>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum TrialOutcome {
    Passed {
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
        account: String,
    },
    Failed {
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TrialStatus {
    pub revision: String,
    pub outcome: Option<TrialOutcome>,
}

impl AuthState {
    pub fn prepare_trial(&self, sign_in: Arc<OidcSignIn>, revision: String, by: UserId) {
        self.trial.send_replace(Some(Trial {
            sign_in,
            revision,
            prepared_by: by,
            state_hash: None,
            outcome: None,
        }));
    }

    pub fn trial_status(&self) -> Option<TrialStatus> {
        self.trial.borrow().as_ref().map(|trial| TrialStatus {
            revision: trial.revision.clone(),
            outcome: trial.outcome.clone(),
        })
    }

    pub fn passed_trial(&self, revision: &str) -> Option<Arc<OidcSignIn>> {
        self.trial
            .borrow()
            .as_ref()
            .filter(|trial| {
                trial.revision == revision
                    && matches!(trial.outcome, Some(TrialOutcome::Passed { .. }))
            })
            .map(|trial| Arc::clone(&trial.sign_in))
    }

    pub(crate) fn trial_for(&self, returned_state: &str) -> Option<Arc<OidcSignIn>> {
        let hash = sha256(returned_state);
        self.trial
            .borrow()
            .as_ref()
            .filter(|trial| trial.state_hash == Some(hash))
            .map(|trial| Arc::clone(&trial.sign_in))
    }

    fn record(&self, outcome: TrialOutcome) {
        self.trial.send_modify(|trial| {
            if let Some(trial) = trial {
                trial.state_hash = None;
                trial.outcome = Some(outcome);
            }
        });
    }
}

pub(crate) async fn start(
    State(state): State<AuthState>,
    principal: Principal,
    jar: CookieJar,
) -> Result<(CookieJar, Redirect), AuthError> {
    let sign_in = state
        .trial
        .borrow()
        .as_ref()
        .filter(|trial| trial.prepared_by == principal.user_id)
        .map(|trial| Arc::clone(&trial.sign_in))
        .ok_or(AuthError::NoTrial)?;
    let redirect =
        service::begin_oidc_sign_in(&state.pool, &sign_in, OffsetDateTime::now_utc()).await?;
    let hash = sha256(&redirect.state);
    state.trial.send_modify(|trial| {
        if let Some(trial) = trial {
            trial.state_hash = Some(hash);
            trial.outcome = None;
        }
    });
    Ok((
        sign_in_cookie(jar, redirect.state),
        Redirect::to(redirect.url.as_str()),
    ))
}

pub(crate) async fn finish(
    state: &AuthState,
    sign_in: Arc<OidcSignIn>,
    jar: CookieJar,
    query: CallbackQuery,
) -> (CookieJar, Redirect) {
    let at = OffsetDateTime::now_utc();
    let outcome = match verify(state, &sign_in, &jar, query, at).await {
        Ok(account) => TrialOutcome::Passed { at, account },
        Err(error) => TrialOutcome::Failed {
            at,
            reason: error.to_string(),
        },
    };
    state.record(outcome);
    (without_sign_in_cookie(jar), Redirect::to(SETTINGS_PAGE))
}

async fn verify(
    state: &AuthState,
    sign_in: &OidcSignIn,
    jar: &CookieJar,
    query: CallbackQuery,
    now: OffsetDateTime,
) -> Result<String, AuthError> {
    if let Some(error) = query.error {
        return Err(AuthError::ProviderDeclined(error));
    }
    let (Some(code), Some(returned_state)) = (query.code, query.state) else {
        return Err(AuthError::SignInMismatch);
    };
    let callback = ProviderCallback {
        browser_state: jar.get(SIGN_IN_COOKIE).map(Cookie::value),
        returned_state: &returned_state,
        code: &code,
        request_id: "",
    };
    let identity = service::verify_callback(&state.pool, sign_in, &callback, now).await?;
    sign_in.admission.roles_for(&identity.groups)?;
    Ok(match identity.email {
        Some(email) => format!("{} ({email})", identity.display_name),
        None => identity.display_name,
    })
}
