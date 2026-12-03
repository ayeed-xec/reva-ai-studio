use std::num::NonZeroU32;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use studio_plugin::{Job, JobHandler, PluginState};
use studio_ports::notifier::Notifier;
use studio_ports::roster::Roster;
use studio_ports::submissions::Submissions;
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
    #[serde(default)]
    pub student: Option<Uuid>,
}

impl Job for Remind {
    const KIND: &'static str = "notifications.remind";
    const MAX_ATTEMPTS: NonZeroU32 = NonZeroU32::MIN.saturating_add(9);
}

pub(crate) fn remind(roster: Arc<dyn Roster>, submissions: Arc<dyn Submissions>) -> JobHandler {
    JobHandler::new(move |job: Remind, state: PluginState| {
        let (roster, submissions) = (Arc::clone(&roster), Arc::clone(&submissions));
        async move {
            let classes = reminders::Classes {
                roster: roster.as_ref(),
                submissions: submissions.as_ref(),
            };
            reminders::send(&state, &classes, job).await
        }
    })
}
