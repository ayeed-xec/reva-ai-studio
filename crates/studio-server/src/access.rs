use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;
use studio_plugin::{Caller, Permission};

use crate::error::ServerError;

pub(crate) async fn authorize(
    permission: Permission,
    request: Request,
    next: Next,
) -> Result<Response, ServerError> {
    let caller = request
        .extensions()
        .get::<Caller>()
        .ok_or(ServerError::SignInRequired)?;
    if !caller.holds(permission) {
        return Err(ServerError::Forbidden(permission));
    }
    Ok(next.run(request).await)
}
