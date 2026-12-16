//! Events that plugins publish and subscribe to.
//!
//! A plugin names another plugin's event only through this module, never through that
//! plugin's crate, so no plugin crate depends on another.
//!
//! ```
//! use studio_plugin::Event;
//! use studio_plugin::events::SampleSignalled;
//!
//! assert_eq!(SampleSignalled::NAME, "sample.signalled");
//! ```

mod decision;
mod notebook;
mod notification;
pub mod teaching;

pub use self::decision::{
    AccountDisabled, DISABLED_ACCOUNT_JOBS, Decision, DecisionKind, DisabledAccountJob,
    REVOKE_GATEWAY_ACCESS_JOB, STOP_NOTEBOOKS_JOB, STOP_REPORT_MAIL_JOB,
};
pub use self::notebook::{NotebookStopped, NotebookSubmitted};
pub use self::notification::{AttachedFile, NotificationRequested, NotificationWithFiles};

use crate::{Event, UserId};

/// The sample plugin received a signal from a caller.
///
/// Published only by `studio-sample`, the plugin that exercises this contract in tests.
///
/// ```
/// use studio_plugin::UserId;
/// use studio_plugin::events::SampleSignalled;
/// use uuid::Uuid;
///
/// let event = SampleSignalled {
///     user: UserId::from_uuid(Uuid::nil()),
///     text: "ready".to_owned(),
/// };
///
/// assert_eq!(event.text, "ready");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleSignalled {
    /// Who sent the signal.
    pub user: UserId,
    /// What they sent.
    pub text: String,
}

impl Event for SampleSignalled {
    const NAME: &'static str = "sample.signalled";
}
