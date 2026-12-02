use axum::extract::Request;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use studio_auth::error::AuthError;
use studio_auth::session::Principal;
use studio_plugin::{Caller, Permission, UserId};

pub(crate) async fn identify(
    signed_in: Result<Principal, AuthError>,
    mut request: Request,
    next: Next,
) -> Response {
    match signed_in {
        Ok(principal) => {
            request.extensions_mut().insert(caller(&principal));
            request.extensions_mut().insert(principal);
        }
        Err(AuthError::NotSignedIn) => {}
        Err(error) => return error.into_response(),
    }
    next.run(request).await
}

fn caller(principal: &Principal) -> Caller {
    Caller::new(
        UserId::from_uuid(principal.user_id.as_uuid()),
        principal
            .persona
            .permissions()
            .iter()
            .map(|permission| Permission::new(permission.name())),
    )
}
