use std::sync::Arc;

use studio_compute::provider::ComputeProvider;
use studio_ports::metrics::MetricsSource;

use crate::domain::names::SliceId;
use crate::domain::slice::Slice;
use crate::grants::GrantBalance;
use crate::settings::Settings;

pub struct Desk {
    pub settings: Settings,
    pub compute: Arc<dyn ComputeProvider>,
    pub metrics: Arc<dyn MetricsSource>,
    pub grants: Arc<dyn GrantBalance>,
}

impl Desk {
    pub fn slice(&self, id: &SliceId) -> Option<&Slice> {
        self.settings.slices.iter().find(|slice| slice.id == *id)
    }
}
