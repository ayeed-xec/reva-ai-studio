use std::num::NonZeroU32;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use studio_plugin::{Job, JobHandler, PluginState};
use studio_ports::notifier::Notifier;
use studio_ports::roster::Roster;
use uuid::Uuid;

use crate::domain::DeliveryId;
use crate::reminders;
use crate::service;

#[derive(Serialize, Deserialize)]
pub(crate) struct Deliver {
    pub delivery: DeliveryId,
}

impl Job for Deliver {
    const KIND: &'static str = "notifications.deliver";
    const MAX_ATTEMPTS: NonZeroU32 = NonZeroU32::MIN.saturating_add(9);
}

pub(crate) fn deliver(notifier: Arc<dyn Notifier>) -> JobHandler {
    JobHandler::new(move |job: Deliver, state: PluginState| {
        let notifier = Arc::clone(&notifier);
        async move { service::deliver(&state, notifier.as_ref(), job.delivery).await }
    })
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) enum Reminder {
    NewLab,
    DueSoon { due_at: i64 },
    GradesReleased,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Remind {
    pub assignment: Uuid,
    pub batch: Uuid,
    pub reminder: Reminder,
}

impl Job for Remind {
    const KIND: &'static str = "notifications.remind";
    const MAX_ATTEMPTS: NonZeroU32 = NonZeroU32::MIN.saturating_add(9);
}

pub(crate) fn remind(roster: Arc<dyn Roster>) -> JobHandler {
    JobHandler::new(move |job: Remind, state: PluginState| {
        let roster = Arc::clone(&roster);
        async move { reminders::send(&state, roster.as_ref(), job).await }
    })
}
