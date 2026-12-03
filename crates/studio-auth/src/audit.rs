use sqlx::PgPool;
use studio_db::DbError;
use studio_db::audit::{AuditId, NewAuditEvent};
use studio_db::store;
use time::OffsetDateTime;

use crate::user::UserId;

pub const EMERGENCY_SIGN_IN: &str = "/api/auth/local/sign-in/emergency";
pub const TRIAL_PASSED: &str = "/api/auth/oidc/trial/passed";
pub const TRIAL_FAILED: &str = "/api/auth/oidc/trial/failed";
const PLUGIN: &str = "auth";

pub(crate) struct SignInEvent<'a> {
    pub request_id: &'a str,
    pub actor: Option<UserId>,
    pub method: &'a str,
    pub path: &'a str,
    pub status: u16,
}

pub(crate) async fn record(
    pool: &PgPool,
    event: &SignInEvent<'_>,
    at: OffsetDateTime,
) -> Result<(), DbError> {
    let id = AuditId::generate();
    store::begin_audit(
        pool,
        &NewAuditEvent {
            id,
            request_id: event.request_id,
            actor: event.actor.map(UserId::as_uuid),
            method: event.method,
            path: event.path,
            plugin: Some(PLUGIN),
            at,
        },
    )
    .await?;
    store::finish_audit(pool, id, event.status, at).await
}
