//! The contract between the REVA AI Studio host and the feature plugins compiled into it.
//!
//! A plugin implements [`Plugin`]. The host mounts its [`Routes`] under `/api/<id>` inside
//! the audited router, refuses any request whose [`Caller`] lacks the route's [`Permission`],
//! serves its [`NavEntry`] items at `/api/shell/nav`, runs its [`JobHandler`]s on the job
//! runner and delivers the [`events`] it subscribes to.
//!
//! ```
//! use axum::routing::get;
//! use studio_plugin::{Permission, Plugin, Routes};
//!
//! const OPEN_LAB: Permission = Permission::new("labs.open");
//!
//! struct Labs;
//!
//! impl Plugin for Labs {
//!     fn id(&self) -> &'static str {
//!         "labs"
//!     }
//!
//!     fn permissions(&self) -> &'static [Permission] {
//!         &[OPEN_LAB]
//!     }
//!
//!     fn routes(&self) -> Routes {
//!         Routes::new().route("/labs", OPEN_LAB, get(|| async { "[]" }))
//!     }
//! }
//! ```

#![forbid(unsafe_code)]

mod access;
mod bus;
mod clock;
pub mod events;
mod jobs;
mod plugin;
mod policy;
mod problem;
mod routes;

pub use access::{Caller, Catalogue, Permission, Reach, Scope, UserId};
pub use bus::{Event, EventBus, Subscription};
pub use clock::{
    Clock, ManualClock, STUDIO_OFFSET, SystemClock, day_text, studio_date, studio_date_time,
};
pub use jobs::{
    IdempotencyKey, InvalidIdempotencyKey, Job, JobFailure, JobHandler, JobQueue, JobQueueError,
};
pub use plugin::{NavEntry, Plugin, PluginState, WorkCheck};
pub use policy::{BatchRule, Features, Policy, PolicyError, PolicyField, PolicyKind, PolicyOption};
pub use problem::Problem;
pub use routes::{Route, Routes};

#[macro_export]
macro_rules! studio_time_zone {
    () => {
        "Asia/Kolkata"
    };
}

pub const STUDIO_TIME_ZONE: &str = studio_time_zone!();
