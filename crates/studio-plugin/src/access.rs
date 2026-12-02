use std::collections::BTreeSet;
use std::fmt;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Problem;

/// A named capability that a route or a navigation entry requires.
///
/// Names have the form `<plugin id>.<action>`. The host refuses to start a plugin that
/// declares a permission outside its own id, and checks permissions by name, never by persona.
///
/// ```
/// use studio_plugin::Permission;
///
/// const OPEN_LAB: Permission = Permission::new("labs.open");
///
/// assert_eq!(OPEN_LAB.name(), "labs.open");
/// assert_eq!(OPEN_LAB.to_string(), "labs.open");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Permission(&'static str);

impl Permission {
    /// Reading the navigation shell at `/api/shell/nav`. Every persona holds it.
    pub const SHELL_NAVIGATE: Self = Self::new("shell.navigate");

    /// Names a permission. Declare it as a `const` in the plugin that owns it.
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    /// The full name, such as `labs.open`.
    pub const fn name(self) -> &'static str {
        self.0
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

/// The identity of a person, the same in every plugin.
///
/// ```
/// use studio_plugin::UserId;
/// use uuid::Uuid;
///
/// let id = UserId::from_uuid(Uuid::nil());
///
/// assert_eq!(id.as_uuid(), Uuid::nil());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UserId(Uuid);

impl UserId {
    /// Wraps the id stored in the users table.
    pub const fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    /// The id as stored in the database.
    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

/// The signed-in person making a request, with the permissions their persona grants.
///
/// Authentication inserts a `Caller` into the request extensions before the request reaches
/// the router. The host refuses a route whose permission the caller does not hold, so a
/// handler that extracts `Caller` only runs for an authorised person.
///
/// ```
/// use studio_plugin::{Caller, Permission, UserId};
/// use uuid::Uuid;
///
/// const OPEN_LAB: Permission = Permission::new("labs.open");
///
/// let caller = Caller::new(UserId::from_uuid(Uuid::nil()), [OPEN_LAB]);
///
/// assert!(caller.holds(OPEN_LAB));
/// assert!(!caller.holds(Permission::new("labs.publish")));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    user: UserId,
    permissions: BTreeSet<Permission>,
}

impl Caller {
    /// A caller holding exactly the given permissions.
    pub fn new(user: UserId, permissions: impl IntoIterator<Item = Permission>) -> Self {
        Self {
            user,
            permissions: permissions.into_iter().collect(),
        }
    }

    /// The person making the request.
    pub fn user(&self) -> UserId {
        self.user
    }

    /// Whether the caller's persona grants `permission`.
    pub fn holds(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Caller {
    type Rejection = Problem;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(
            parts
                .extensions
                .get::<Self>()
                .cloned()
                .ok_or_else(Problem::sign_in_required),
        )
    }
}
