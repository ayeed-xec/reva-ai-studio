use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Problem;

/// A named capability that a route or a navigation entry requires.
///
/// Names have the form `<plugin id>.<action>`. The host refuses to start a plugin that
/// declares a permission outside its own id, and checks permissions by name, never by role.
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
    /// Reading the navigation shell at `/api/shell/nav`. Every built-in role holds it.
    pub const SHELL_NAVIGATE: Self = Self::new("shell.navigate");

    /// Reading roles, who holds them and their history.
    pub const ROLES_VIEW: Self = Self::new("roles.view");

    /// Creating, editing, deleting, giving and removing roles. The built-in Admin role always
    /// holds it, and at least one person always holds it everywhere.
    pub const ROLES_MANAGE: Self = Self::new("roles.manage");

    /// Reading and changing the studio's sign-in and connection settings, and restarting it.
    /// No built-in role but Admin holds it.
    pub const SETTINGS_MANAGE: Self = Self::new("settings.manage");

    pub const FEATURES_MANAGE: Self = Self::new("settings.features");

    pub const ADDONS_INSTALL: Self = Self::new("extensions.install");

    pub const COMPUTE_RESEARCH: Self = Self::new("compute.research");

    pub const COMPUTE_RESEARCH_FINETUNE: Self = Self::new("compute.research_finetune");

    /// The permissions the host itself owns. Any plugin route may require them without
    /// declaring them.
    ///
    /// ```
    /// use studio_plugin::Permission;
    ///
    /// assert!(Permission::HOST.contains(&Permission::ROLES_MANAGE));
    /// ```
    pub const HOST: [Self; 8] = [
        Self::SHELL_NAVIGATE,
        Self::ROLES_VIEW,
        Self::ROLES_MANAGE,
        Self::SETTINGS_MANAGE,
        Self::FEATURES_MANAGE,
        Self::ADDONS_INSTALL,
        Self::COMPUTE_RESEARCH,
        Self::COMPUTE_RESEARCH_FINETUNE,
    ];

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

/// One batch or one lab: the place a scoped role assignment applies to.
///
/// ```
/// use studio_plugin::Scope;
/// use uuid::Uuid;
///
/// let batch = Scope::Batch(Uuid::nil());
///
/// assert_eq!(serde_json::to_value(batch)?, serde_json::json!({ "kind": "batch", "id": Uuid::nil() }));
/// # Ok::<(), serde_json::Error>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "lowercase")]
pub enum Scope {
    /// A batch of students, by its id in the people plugin.
    Batch(Uuid),
    /// A lab, by its id in the labs plugin.
    Lab(Uuid),
}

/// Where a caller holds a permission.
///
/// ```
/// use std::collections::BTreeSet;
/// use studio_plugin::{Reach, Scope};
/// use uuid::Uuid;
///
/// let batch = Scope::Batch(Uuid::nil());
///
/// assert!(Reach::Everywhere.covers(batch));
/// assert!(Reach::Within(BTreeSet::from([batch])).covers(batch));
/// assert!(!Reach::Within(BTreeSet::new()).covers(batch));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Granted by a role held for the whole studio.
    Everywhere,
    /// Granted only for these batches and labs.
    Within(BTreeSet<Scope>),
}

impl Reach {
    /// Whether the permission applies at `scope`.
    pub fn covers(&self, scope: Scope) -> bool {
        match self {
            Self::Everywhere => true,
            Self::Within(scopes) => scopes.contains(&scope),
        }
    }
}

/// The signed-in person making a request, with the permissions their roles grant and where.
///
/// Authentication inserts a `Caller` into the request extensions before the request reaches
/// the router. The host refuses a route whose permission the caller holds nowhere, so a
/// handler that extracts `Caller` only runs for a person who holds it somewhere. A handler that
/// touches one batch or lab checks [`holds_on`](Caller::holds_on); one that lists them filters
/// by [`reach`](Caller::reach).
///
/// ```
/// use studio_plugin::{Caller, Permission, Reach, Scope, UserId};
/// use uuid::Uuid;
///
/// const OPEN_LAB: Permission = Permission::new("labs.open");
/// const REVIEW: Permission = Permission::new("grading.review");
/// let batch = Scope::Batch(Uuid::now_v7());
///
/// let caller = Caller::new(UserId::from_uuid(Uuid::nil()), [OPEN_LAB]).granted_on(REVIEW, batch);
///
/// assert!(caller.holds(OPEN_LAB));
/// assert!(caller.holds(REVIEW));
/// assert!(caller.holds_on(REVIEW, batch));
/// assert!(!caller.holds_on(REVIEW, Scope::Batch(Uuid::nil())));
/// assert_eq!(caller.reach(OPEN_LAB), Some(&Reach::Everywhere));
/// assert!(!caller.holds(Permission::new("labs.publish")));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    user: UserId,
    grants: BTreeMap<Permission, Reach>,
}

impl Caller {
    /// A caller holding exactly the given permissions everywhere.
    pub fn new(user: UserId, permissions: impl IntoIterator<Item = Permission>) -> Self {
        Self {
            user,
            grants: permissions
                .into_iter()
                .map(|permission| (permission, Reach::Everywhere))
                .collect(),
        }
    }

    /// The same caller, also holding `permission` at `scope`. A permission already held
    /// everywhere stays held everywhere.
    #[must_use]
    pub fn granted_on(mut self, permission: Permission, scope: Scope) -> Self {
        match self
            .grants
            .entry(permission)
            .or_insert_with(|| Reach::Within(BTreeSet::new()))
        {
            Reach::Everywhere => {}
            Reach::Within(scopes) => {
                scopes.insert(scope);
            }
        }
        self
    }

    /// The person making the request.
    pub fn user(&self) -> UserId {
        self.user
    }

    /// Whether the caller holds `permission` anywhere: the route guard and the navigation
    /// filter use this.
    pub fn holds(&self, permission: Permission) -> bool {
        self.grants.contains_key(&permission)
    }

    /// Whether the caller holds `permission` everywhere or at `scope`.
    pub fn holds_on(&self, permission: Permission, scope: Scope) -> bool {
        self.grants
            .get(&permission)
            .is_some_and(|reach| reach.covers(scope))
    }

    /// Where the caller holds `permission`, for filtering a list.
    pub fn reach(&self, permission: Permission) -> Option<&Reach> {
        self.grants.get(&permission)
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

/// Every permission the running studio knows, and which of them may be held for one batch or
/// one lab.
///
/// The host builds it from [`Permission::HOST`] and each plugin's
/// [`permissions`](crate::Plugin::permissions) and
/// [`scoped_permissions`](crate::Plugin::scoped_permissions), and puts it in every request's
/// extensions.
///
/// ```
/// use studio_plugin::{Catalogue, Permission};
///
/// const REVIEW: Permission = Permission::new("grading.review");
/// const CONFIGURE: Permission = Permission::new("admin.configure");
///
/// let catalogue = Catalogue::new([REVIEW, CONFIGURE], [REVIEW]);
///
/// assert_eq!(catalogue.find("grading.review"), Some(REVIEW));
/// assert_eq!(catalogue.find("roles.manage"), Some(Permission::ROLES_MANAGE));
/// assert_eq!(catalogue.find("cluster.view"), None);
/// assert!(catalogue.is_scopable(REVIEW));
/// assert!(!catalogue.is_scopable(CONFIGURE));
/// ```
#[derive(Clone, Debug, Default)]
pub struct Catalogue {
    known: Arc<BTreeMap<&'static str, Permission>>,
    scopable: Arc<BTreeSet<Permission>>,
}

impl Catalogue {
    /// The host's permissions plus `known`, of which `scopable` may be held per batch or lab.
    pub fn new(
        known: impl IntoIterator<Item = Permission>,
        scopable: impl IntoIterator<Item = Permission>,
    ) -> Self {
        Self {
            known: Arc::new(
                Permission::HOST
                    .into_iter()
                    .chain(known)
                    .map(|permission| (permission.name(), permission))
                    .collect(),
            ),
            scopable: Arc::new(scopable.into_iter().collect()),
        }
    }

    /// The permission with this name, if the studio knows it.
    pub fn find(&self, name: &str) -> Option<Permission> {
        self.known.get(name).copied()
    }

    /// Every known permission, in name order.
    pub fn permissions(&self) -> impl Iterator<Item = Permission> + '_ {
        self.known.values().copied()
    }

    /// Whether `permission` may be held for one batch or one lab.
    pub fn is_scopable(&self, permission: Permission) -> bool {
        self.scopable.contains(&permission)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Catalogue {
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
