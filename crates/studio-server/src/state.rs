use std::collections::BTreeSet;
use std::sync::Arc;

use studio_observability::Metrics;
use studio_plugin::PluginState;

use crate::registry::Registry;
use crate::shell;

#[derive(Clone)]
pub struct HostState {
    pub(crate) plugin: PluginState,
    pub(crate) metrics: Arc<Metrics>,
    mounted: Arc<BTreeSet<&'static str>>,
}

impl HostState {
    pub fn new(plugin: PluginState, metrics: Arc<Metrics>, registry: &Registry) -> Self {
        let mounted = registry.ids().chain([shell::ID]).collect();
        Self {
            plugin,
            metrics,
            mounted: Arc::new(mounted),
        }
    }

    pub(crate) fn plugin_for(&self, path: &str) -> Option<&'static str> {
        let segment = path.strip_prefix("/api/")?.split('/').next()?;
        self.mounted.get(segment).copied()
    }
}
