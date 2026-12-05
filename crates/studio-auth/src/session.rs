use serde::{Deserialize, Serialize};
use studio_plugin::Scope;
use time::{Duration, OffsetDateTime};

use crate::token::{random_url_safe, sha256};
use crate::user::UserId;

pub const SESSION_COOKIE: &str = "__Host-studio_session";
pub const SIGN_IN_COOKIE: &str = "__Host-studio_sign_in";
pub const SESSION_LIFETIME: Duration = Duration::hours(12);
pub const SIGN_IN_LIFETIME: Duration = Duration::minutes(10);

pub struct SessionToken(String);

impl SessionToken {
    pub(crate) fn generate() -> Result<Self, getrandom::Error> {
        random_url_safe().map(Self)
    }

    pub(crate) fn from_cookie(value: &str) -> Self {
        Self(value.to_owned())
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn hash(&self) -> [u8; 32] {
        sha256(&self.0)
    }
}

pub struct NewSession {
    pub token: SessionToken,
    pub expires_at: OffsetDateTime,
    pub user_id: UserId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignedIn(pub UserId);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Principal {
    pub user_id: UserId,
    pub display_name: String,
    pub roles: Vec<String>,
    pub grants: Vec<Grant>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub permission: String,
    pub scope: Option<Scope>,
}
