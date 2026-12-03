use std::collections::BTreeSet;
use std::sync::Arc;

use studio_extensions::Extensions;
use studio_observability::Metrics;
use studio_plugin::PluginState;

use crate::registry::Registry;
use crate::settings::{self, Settings};
use crate::shell;

#[derive(Clone)]
pub struct HostState {
    pub(crate) plugin: PluginState,
    pub(crate) metrics: Arc<Metrics>,
    pub(crate) extensions: Option<Extensions>,
    pub(crate) settings: Option<Settings>,
    mounted: Arc<BTreeSet<&'static str>>,
}

impl HostState {
    pub fn new(plugin: PluginState, metrics: Arc<Metrics>, registry: &Registry) -> Self {
        let mounted = registry.ids().chain([shell::ID, settings::ID]).collect();
        Self {
            plugin,
            metrics,
            extensions: None,
            settings: None,
            mounted: Arc::new(mounted),
        }
    }

    #[must_use]
    pub fn with_extensions(mut self, extensions: Extensions) -> Self {
        self.extensions = Some(extensions);
        self
    }

    #[must_use]
    pub fn with_settings(mut self, settings: Settings) -> Self {
        self.settings = Some(settings);
        self
    }

    pub(crate) fn plugin_for(&self, path: &str) -> Option<&'static str> {
        let segment = path.strip_prefix("/api/")?.split('/').next()?;
        self.mounted.get(segment).copied()
    }
}
