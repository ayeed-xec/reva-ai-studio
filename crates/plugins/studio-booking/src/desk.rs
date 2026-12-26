use std::sync::Arc;

use studio_compute::cards::CardOps;
use studio_compute::names::Namespace;
use studio_compute::provider::ComputeProvider;
use studio_ports::metrics::MetricsSource;

use crate::aidaptiv::Aidaptiv;
use crate::domain::names::SliceId;
use crate::domain::slice::Slice;
use crate::grants::GrantBalance;
use crate::reconcile::LastCheck;
use crate::settings::Settings;

pub struct Desk {
    pub settings: Settings,
    pub compute: Arc<dyn ComputeProvider>,
    pub metrics: Arc<dyn MetricsSource>,
    pub grants: Arc<dyn GrantBalance>,
    pub last_check: Arc<LastCheck>,
    pub aidaptiv: Option<Aidaptiv>,
    pub cards: Option<Arc<dyn CardOps>>,
    pub finetune: Option<Namespace>,
}

impl Desk {
    pub fn slice(&self, id: &SliceId) -> Option<&Slice> {
        self.settings.slices.iter().find(|slice| slice.id == *id)
    }
}
