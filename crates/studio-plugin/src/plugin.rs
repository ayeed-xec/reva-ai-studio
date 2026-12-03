use std::sync::Arc;

use futures::future::BoxFuture;
use studio_db::Db;

use crate::{
    Clock, Event, EventBus, Features, JobHandler, JobQueue, Permission, Persona, Policy,
    PolicyField, Routes, Subscription,
};

pub type WorkCheck = BoxFuture<'static, Result<Vec<String>, String>>;

/// A feature compiled into the host.
///
/// The host calls each method once at start-up. It mounts [`routes`](Plugin::routes) under
/// `/api/<id>` inside the audited router, refuses to start when a route or navigation entry
/// uses a permission the plugin did not declare, serves [`nav`](Plugin::nav) filtered by the
/// caller's permissions, starts [`jobs`](Plugin::jobs) on the job runner and wires
/// [`subscriptions`](Plugin::subscriptions) to the event bus.
///
/// ```
/// use axum::routing::get;
/// use studio_plugin::{NavEntry, Permission, Plugin, Routes};
///
/// const OPEN_LAB: Permission = Permission::new("labs.open");
///
/// struct Labs;
///
/// impl Plugin for Labs {
///     fn id(&self) -> &'static str {
///         "labs"
///     }
///
///     fn permissions(&self) -> &'static [Permission] {
///         &[OPEN_LAB]
///     }
///
///     fn routes(&self) -> Routes {
///         Routes::new().route("/labs", OPEN_LAB, get(|| async { "[]" }))
///     }
///
///     fn nav(&self) -> &'static [NavEntry] {
///         &[NavEntry { section: "Learn", label: "Labs", path: "/labs", permission: OPEN_LAB }]
///     }
/// }
///
/// assert_eq!(Labs.nav().len(), 1);
/// ```
pub trait Plugin: Send + Sync + 'static {
    /// The plugin id: lowercase letters and digits, used in `/api/<id>`, in permission names
    /// and as the prefix of the plugin's table names.
    fn id(&self) -> &'static str;

    /// Every permission the plugin's routes and navigation entries use.
    fn permissions(&self) -> &'static [Permission];

    /// The declared permissions whose handlers check [`Caller::holds_on`](crate::Caller::holds_on)
    /// or filter by [`Caller::reach`](crate::Caller::reach), so a role held for one batch or lab
    /// may grant them. A role held for one batch or lab grants no other permission.
    ///
    /// ```
    /// use axum::routing::get;
    /// use studio_plugin::{Permission, Plugin, Routes};
    ///
    /// const REVIEW: Permission = Permission::new("grading.review");
    ///
    /// struct Grading;
    ///
    /// impl Plugin for Grading {
    ///     fn id(&self) -> &'static str {
    ///         "grading"
    ///     }
    ///
    ///     fn permissions(&self) -> &'static [Permission] {
    ///         &[REVIEW]
    ///     }
    ///
    ///     fn scoped_permissions(&self) -> &'static [Permission] {
    ///         &[REVIEW]
    ///     }
    ///
    ///     fn routes(&self) -> Routes {
    ///         Routes::new().route("/reviews", REVIEW, get(|| async { "[]" }))
    ///     }
    /// }
    ///
    /// assert_eq!(Grading.scoped_permissions(), &[REVIEW]);
    /// ```
    fn scoped_permissions(&self) -> &'static [Permission] {
        &[]
    }

    /// The routes served under `/api/<id>`.
    fn routes(&self) -> Routes;

    /// Links shown in the navigation shell.
    fn nav(&self) -> &'static [NavEntry] {
        &[]
    }

    /// Handlers for the background jobs the plugin enqueues.
    fn jobs(&self) -> Vec<JobHandler> {
        Vec::new()
    }

    /// Reactions to events published by other plugins.
    fn subscriptions(&self) -> Vec<Subscription> {
        Vec::new()
    }

    fn title(&self) -> &'static str {
        self.id()
    }

    fn summary(&self) -> &'static str {
        ""
    }

    fn policies(&self) -> &'static [PolicyField] {
        &[]
    }

    fn withheld(&self, _policy: &Policy, _persona: Persona) -> Vec<Permission> {
        Vec::new()
    }

    fn running_work(&self, _state: PluginState) -> WorkCheck {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// A link in the navigation shell, shown only to callers holding its permission.
///
/// The shell groups links under their section heading, in the order sections first appear.
///
/// ```
/// use studio_plugin::{NavEntry, Permission};
///
/// const BOOK_GPU: NavEntry = NavEntry {
///     section: "Compute",
///     label: "Book GPU",
///     path: "/booking",
///     permission: Permission::new("booking.book_researcher_slice"),
/// };
///
/// assert_eq!(BOOK_GPU.path, "/booking");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavEntry {
    /// The heading the link is grouped under, such as `Learn` or `Administration`.
    pub section: &'static str,
    /// The text of the link.
    pub label: &'static str,
    /// The web app route the link opens.
    pub path: &'static str,
    /// The permission a caller needs to see the link.
    pub permission: Permission,
}

/// What every plugin handler, job and subscriber is given.
///
/// ```
/// use axum::extract::State;
/// use studio_plugin::PluginState;
///
/// async fn server_time(State(state): State<PluginState>) -> String {
///     state.clock.now().to_string()
/// }
/// ```
#[derive(Clone)]
pub struct PluginState {
    /// The database pool.
    pub db: Db,
    /// The in-process event bus.
    pub bus: EventBus,
    /// The durable job queue.
    pub jobs: JobQueue,
    /// The source of the current time.
    pub clock: Arc<dyn Clock>,
    pub features: Features,
}

impl PluginState {
    /// The state the host hands to every plugin.
    pub fn new(db: Db, bus: EventBus, clock: Arc<dyn Clock>) -> Self {
        let jobs = JobQueue::new(db.clone(), Arc::clone(&clock));
        Self {
            db,
            bus,
            jobs,
            clock,
            features: Features::new(),
        }
    }

    #[must_use]
    pub fn with_features(mut self, features: Features) -> Self {
        self.features = features;
        self
    }

    pub fn policy(&self) -> Policy {
        self.features.policy()
    }

    /// Delivers `event` to every subscriber of its type without waiting for them.
    pub fn publish<E: Event>(&self, event: &E) {
        self.bus.publish(event, self);
    }
}
