use axum::routing::MethodRouter;

use crate::{Permission, PluginState};

/// The HTTP routes a plugin serves, each with the permission it requires.
///
/// The host mounts them under `/api/<plugin id>` inside the audited router and refuses a
/// request whose caller lacks the route's permission before the handler runs. A plugin has
/// no other way to add a route, so no route exists without a permission.
///
/// ```
/// use axum::routing::{get, post};
/// use studio_plugin::{Permission, Routes};
///
/// const OPEN_LAB: Permission = Permission::new("labs.open");
/// const AUTHOR_LAB: Permission = Permission::new("labs.author");
///
/// let routes: Routes = Routes::new()
///     .route("/labs", OPEN_LAB, get(|| async { "[]" }))
///     .route("/labs", AUTHOR_LAB, post(|| async { "{}" }));
///
/// assert_eq!(routes.iter().count(), 2);
/// ```
#[derive(Clone)]
pub struct Routes<S = PluginState> {
    routes: Vec<Route<S>>,
}

impl<S> Routes<S> {
    /// A plugin with no routes yet.
    pub fn new() -> Self {
        Self { routes: Vec::new() }
    }

    /// Adds `handler` at `path`, open only to callers holding `permission`.
    ///
    /// Adding the same path twice with different methods gives each method its own permission.
    #[must_use]
    pub fn route(
        mut self,
        path: &'static str,
        permission: Permission,
        handler: MethodRouter<S>,
    ) -> Self {
        self.routes.push(Route {
            path,
            permission,
            handler,
        });
        self
    }

    /// The routes in the order they were added.
    pub fn iter(&self) -> impl Iterator<Item = &Route<S>> {
        self.routes.iter()
    }
}

impl<S> Default for Routes<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S> IntoIterator for Routes<S> {
    type Item = Route<S>;
    type IntoIter = std::vec::IntoIter<Route<S>>;

    fn into_iter(self) -> Self::IntoIter {
        self.routes.into_iter()
    }
}

/// One path, its handlers and the permission they require.
///
/// ```
/// use axum::routing::get;
/// use studio_plugin::{Permission, Routes};
///
/// const OPEN_LAB: Permission = Permission::new("labs.open");
///
/// let routes: Routes = Routes::new().route("/labs", OPEN_LAB, get(|| async { "[]" }));
/// let route = routes.iter().next();
///
/// assert_eq!(route.map(|route| route.permission()), Some(OPEN_LAB));
/// ```
#[derive(Clone)]
pub struct Route<S = PluginState> {
    path: &'static str,
    permission: Permission,
    handler: MethodRouter<S>,
}

impl<S> Route<S> {
    /// The path relative to the plugin's mount point, such as `/labs`.
    pub fn path(&self) -> &'static str {
        self.path
    }

    /// The permission a caller needs for every method at this path.
    pub fn permission(&self) -> Permission {
        self.permission
    }

    /// The handlers, for the host to mount.
    pub fn into_handler(self) -> MethodRouter<S> {
        self.handler
    }
}
