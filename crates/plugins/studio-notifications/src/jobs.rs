use std::num::NonZeroU32;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use studio_plugin::{Job, JobHandler, PluginState};
use studio_ports::notifier::Notifier;

use crate::domain::DeliveryId;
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
