use axum::extract::{FromRef, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use studio_auth::error::AuthError;
use studio_auth::http::AuthState;
use studio_auth::session::Principal;
use studio_plugin::{Caller, Catalogue, UserId};

#[derive(Clone)]
pub(crate) struct Sessions {
    auth: AuthState,
    catalogue: Catalogue,
}

impl Sessions {
    pub(crate) fn new(auth: AuthState, catalogue: Catalogue) -> Self {
        Self { auth, catalogue }
    }
}

impl FromRef<Sessions> for AuthState {
    fn from_ref(sessions: &Sessions) -> Self {
        sessions.auth.clone()
    }
}

pub(crate) async fn identify(
    State(sessions): State<Sessions>,
    signed_in: Result<Principal, AuthError>,
    mut request: Request,
    next: Next,
) -> Response {
    match signed_in {
        Ok(principal) => {
            request
                .extensions_mut()
                .insert(caller(&principal, &sessions.catalogue));
            request.extensions_mut().insert(principal);
        }
        Err(AuthError::NotSignedIn) => {}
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
