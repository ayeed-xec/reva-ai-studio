use axum::extract::{FromRef, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use studio_auth::error::AuthError;
use studio_auth::http::AuthState;
use studio_auth::service;
use studio_auth::session::Principal;
use studio_datasets::SYNC_PATH;
use studio_plugin::{Caller, Catalogue, PluginState, UserId};

use crate::settings::FeatureList;

const KEY_PATH: &str = "/api/gateway/v1/";
const API_KEY_HEADER: &str = "x-api-key";

#[derive(Clone)]
pub(crate) struct Sessions {
    auth: AuthState,
    catalogue: Catalogue,
    plugin: PluginState,
    features: FeatureList,
}

impl Sessions {
    pub(crate) fn new(
        auth: AuthState,
        catalogue: Catalogue,
        plugin: PluginState,
        features: FeatureList,
    ) -> Self {
        Self {
            auth,
            catalogue,
            plugin,
            features,
        }
    }

    fn admit(&self, principal: Principal) -> Principal {
        self.features.admit(&self.plugin.features, principal)
    }

    async fn key_principal(&self, key: &Key) -> Option<Principal> {
        let now = self.plugin.clock.now();
        let pool = self.plugin.db.pool();
        let user = match key {
            Key::Gateway(secret) => studio_gateway::access_key_owner(pool, secret, now)
                .await
                .ok()??
                .as_uuid(),
            Key::DatasetCopy(secret) => studio_datasets::sync_token_owner(pool, secret, now)
                .await
                .ok()??,
        };
        let user = studio_auth::user::UserId::from_uuid(user);
        service::principal_of_user(pool, user, now).await.ok()?
    }
}

impl FromRef<Sessions> for AuthState {
    fn from_ref(sessions: &Sessions) -> Self {
        sessions.auth.clone()
    }
}

enum Key {
    Gateway(String),
    DatasetCopy(String),
}

fn key_secret(request: &Request) -> Option<Key> {
    let path = request.uri().path();
    let gateway = path.starts_with(KEY_PATH);
    if !gateway && path != SYNC_PATH {
        return None;
    }
    let header = |name| {
        request
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    let secret = header(AUTHORIZATION.as_str())
        .and_then(|authorization| authorization.strip_prefix("Bearer "))
        .or_else(|| header(API_KEY_HEADER).filter(|_| gateway))?
        .trim()
        .to_owned();
    Some(if gateway {
        Key::Gateway(secret)
    } else {
        Key::DatasetCopy(secret)
    })
}

pub(crate) async fn identify(
    State(sessions): State<Sessions>,
    signed_in: Result<Principal, AuthError>,
    mut request: Request,
    next: Next,
) -> Response {
    match signed_in {
        Ok(principal) => {
            let principal = sessions.admit(principal);
            request
                .extensions_mut()
                .insert(caller(&principal, &sessions.catalogue));
            request.extensions_mut().insert(principal);
        }
        Err(AuthError::NotSignedIn) => {
            if let Some(secret) = key_secret(&request)
                && let Some(principal) = sessions.key_principal(&secret).await
            {
                let principal = sessions.admit(principal);
                request
                    .extensions_mut()
                    .insert(caller(&principal, &sessions.catalogue));
            }
        }
        Err(error) => return error.into_response(),
    }
    request.extensions_mut().insert(sessions.catalogue);
    next.run(request).await
}

fn caller(principal: &Principal, catalogue: &Catalogue) -> Caller {
    let everywhere = principal
        .grants
        .iter()
        .filter(|grant| grant.scope.is_none())
        .filter_map(|grant| catalogue.find(&grant.permission));
    let caller = Caller::new(UserId::from_uuid(principal.user_id.as_uuid()), everywhere);
    principal
        .grants
        .iter()
        .filter_map(|grant| {
            let permission = catalogue.find(&grant.permission)?;
            let scope = grant.scope?;
            catalogue
                .is_scopable(permission)
                .then_some((permission, scope))
        })
        .fold(caller, |caller, (permission, scope)| {
            caller.granted_on(permission, scope)
        })
}
