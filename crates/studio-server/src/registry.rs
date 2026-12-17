use std::collections::BTreeSet;
use std::sync::Arc;

use studio_chat::Chat;
use studio_gateway::{NoPrivateModels, PrivateModels};
use studio_labs::Labs;
use studio_monitoring::Monitoring;
use studio_notifications::Notifications;
use studio_people::People;
use studio_plugin::{
    Catalogue, JobHandler, NavEntry, Permission, Plugin, PolicyField, Routes, Subscription,
};
use studio_ports::datasets::DatasetImports;
use studio_ports::gpu::GpuDevice;
use studio_ports::grading::GradingRunner;
use studio_ports::traces::{ModelTraces, NoTraces};
use studio_releases::Releases;

use crate::adapters::Ports;
use crate::live::ConsoleAlerts;

pub fn compiled_in(
    ports: &Ports,
    gpus: Vec<GpuDevice>,
) -> Result<Vec<Box<dyn Plugin>>, toml::de::Error> {
    compiled_in_with(
        ports,
        gpus,
        People::new(),
        Arc::new(NoPrivateModels),
        Arc::new(NoTraces),
        None,
        Arc::new(crate::not_set_up::LibraryNotSetUp),
    )
}

pub fn compiled_in_with(
    ports: &Ports,
    gpus: Vec<GpuDevice>,
    people: People,
    private: Arc<dyn PrivateModels>,
    traces: Arc<dyn ModelTraces>,
    grader: Option<Arc<dyn GradingRunner>>,
    dataset_imports: Arc<dyn DatasetImports>,
) -> Result<Vec<Box<dyn Plugin>>, toml::de::Error> {
    let gateway = studio_gateway::Gateway::with_traces(
        Arc::clone(&ports.inference),
        Arc::clone(&ports.labs),
        private,
        traces,
    );
    let gateway = gateway.reading_lab_hours(Arc::new(crate::lab_hours::TimetableLabHours::new(
        ports.pool.clone(),
    )));
    let gateway = match &ports.studio_url {
        Some(studio) => gateway.served_at(studio.as_str()),
        None => gateway,
    };
    let model_use = Arc::new(gateway.class_model_usage(ports.pool.clone()));
    Ok(vec![
        Box::new(studio_access::Access),
        Box::new(studio_admin::Admin::new(Arc::clone(&ports.inference))),
        Box::new(
            Chat::new(
                Arc::clone(&ports.inference),
                gateway.chat_meter(),
                Arc::clone(&ports.roster),
                Arc::clone(&ports.blobs),
            )
            .reading_experiments(Arc::new(crate::experiments::LabExperiments::new(
                ports.pool.clone(),
            ))),
        ),
        Box::new(
            Labs::new(
                Arc::clone(&ports.blobs),
                Arc::clone(&ports.roster),
                Arc::clone(&ports.submissions),
                Arc::clone(&ports.work),
                model_use,
            )
            .grading_trials_with(grader)
            .drafting_with(Arc::clone(&ports.inference))
            .planning_seats_with(Arc::new(crate::planning::PlannerSeats::new(
                ports.pool.clone(),
            )))
            .importing_datasets_with(dataset_imports),
        ),
        Box::new(gateway),
        Box::new(
            studio_insights::Insights::new(Arc::clone(&ports.inference)).with_class_records(
                Arc::new(crate::class_records::HostClassRecords::new(
                    ports.pool.clone(),
                )),
            ),
        ),
        Box::new(monitoring(ports, gpus)),
        Box::new(
            Notifications::new(
                Arc::clone(&ports.notifier),
                ports.teams_channels.clone(),
                Arc::clone(&ports.roster),
                Arc::clone(&ports.submissions),
            )
            .mail_ready(ports.mail_ready),
        ),
        Box::new(people),
        Box::new(
            studio_planner::Planner::new(Arc::new(crate::planner::PlannerDirectory))
                .importing_from(ports.gpu_import.clone()),
        ),
        Box::new(Releases::bundled()?),
    ])
}

fn monitoring(ports: &Ports, gpus: Vec<GpuDevice>) -> Monitoring {
    let monitoring = Monitoring::new(
        Arc::clone(&ports.metrics),
        Arc::clone(&ports.inference),
        gpus,
    )
    .naming_shares(ports.shares.clone())
    .hearing_cluster_alerts(Arc::new(ConsoleAlerts(Arc::clone(
        &ports.live.cluster.console,
    ))));
    match &ports.placement {
        Some(placement) => monitoring
            .placing_workloads(Arc::clone(&placement.compute), placement.namespaces.clone()),
        None => monitoring,
    }
}

pub const BUILT_IN: [(&str, &[Permission]); 20] = [
    ("access", &[]),
    ("admin", studio_admin::PERMISSIONS),
    ("booking", studio_booking::PERMISSIONS),
    ("chat", studio_chat::PERMISSIONS),
    ("clusterops", studio_clusterops::PERMISSIONS),
    ("datasets", studio_datasets::PERMISSIONS),
    ("finetune", studio_finetune::PERMISSIONS),
    ("gateway", studio_gateway::PERMISSIONS),
    ("grading", studio_grading::PERMISSIONS),
    ("insights", studio_insights::PERMISSIONS),
    ("kaggle", studio_kaggle::PERMISSIONS),
    ("labs", studio_labs::PERMISSIONS),
    ("models", studio_models::PERMISSIONS),
    ("monitoring", studio_monitoring::PERMISSIONS),
    ("notebooks", studio_notebooks::PERMISSIONS),
    ("notifications", studio_notifications::PERMISSIONS),
    ("people", studio_people::PERMISSIONS),
    ("planner", studio_planner::PERMISSIONS),
    ("queue", studio_queue::PERMISSIONS),
    ("releases", studio_releases::PERMISSIONS),
];

pub fn built_in_plugin_declaring(permission: &str) -> Option<&'static str> {
    BUILT_IN
        .iter()
        .find(|(_, permissions)| {
            permissions
                .iter()
                .any(|declared| declared.name() == permission)
        })
        .map(|(id, _)| *id)
}

const RESERVED_IDS: [&str; 4] = ["shell", "ext", "auth", "settings"];

pub const ALWAYS_ON: [&str; 4] = ["access", "admin", "people", "releases"];

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    #[error("plugin id {id:?} must be lowercase letters and digits, starting with a letter")]
    InvalidId { id: &'static str },
    #[error("plugin id {id} is reserved for the host")]
    ReservedId { id: &'static str },
    #[error("two plugins use the id {id}")]
    DuplicateId { id: &'static str },
    #[error(
        "plugin {plugin} declares permission {permission}, which must be named {plugin}.<action>"
    )]
    ForeignPermission {
        plugin: &'static str,
        permission: Permission,
    },
    #[error("plugin {plugin} uses permission {permission} on {place} without declaring it")]
    UndeclaredPermission {
        plugin: &'static str,
        permission: Permission,
        place: &'static str,
    },
    #[error("plugin {plugin} has a route {path:?} that does not start with /")]
    InvalidPath {
        plugin: &'static str,
        path: &'static str,
    },
    #[error("plugin {plugin} handles job kind {kind}, which must be named {plugin}.<verb>")]
    ForeignJobKind {
        plugin: &'static str,
        kind: &'static str,
    },
    #[error(
        "plugin {plugin} reacts to events as {subscriber}, which must be named {plugin}.<reaction>"
    )]
    ForeignSubscriber {
        plugin: &'static str,
        subscriber: &'static str,
    },
    #[error("plugin {plugin} declares policy {key}, which must be named {plugin}.<setting>")]
    ForeignPolicy {
        plugin: &'static str,
        key: &'static str,
    },
    #[error("plugin {plugin} declares policy {key} twice")]
    DuplicatePolicy {
        plugin: &'static str,
        key: &'static str,
    },
    #[error("plugin {plugin} declares policy {key}, but {defect}")]
    InvalidPolicy {
        plugin: &'static str,
        key: &'static str,
        defect: String,
    },
    #[error("job kind {kind} has more than one handler")]
    DuplicateJobKind { kind: &'static str },
    #[error(
        "studio.toml enables plugin {id}, which this build does not include; it includes: {available}"
    )]
    UnknownPlugin { id: String, available: String },
}

struct Registered {
    plugin: Arc<dyn Plugin>,
    id: &'static str,
    permissions: &'static [Permission],
    scoped: &'static [Permission],
    routes: Routes,
    nav: &'static [NavEntry],
    jobs: Vec<JobHandler>,
    subscriptions: Vec<Subscription>,
}

pub struct Registry {
    plugins: Vec<Registered>,
}

impl Registry {
    pub fn new(plugins: Vec<Box<dyn Plugin>>) -> Result<Self, RegistryError> {
        let mut ids = BTreeSet::new();
        let mut kinds = BTreeSet::new();
        let mut registered = Vec::with_capacity(plugins.len());
        for plugin in plugins {
            let entry = register(Arc::from(plugin))?;
            if !ids.insert(entry.id) {
                return Err(RegistryError::DuplicateId { id: entry.id });
            }
            for job in &entry.jobs {
                if !kinds.insert(job.kind()) {
                    return Err(RegistryError::DuplicateJobKind { kind: job.kind() });
                }
            }
            registered.push(entry);
        }
        Ok(Self {
            plugins: registered,
        })
    }

    pub fn enabled(
        available: Vec<Box<dyn Plugin>>,
        enabled: &[String],
    ) -> Result<Self, RegistryError> {
        if let Some(unknown) = enabled
            .iter()
            .find(|id| !available.iter().any(|plugin| plugin.id() == id.as_str()))
        {
            let names: Vec<&str> = available.iter().map(|plugin| plugin.id()).collect();
            return Err(RegistryError::UnknownPlugin {
                id: unknown.clone(),
                available: if names.is_empty() {
                    "no plugins".to_owned()
                } else {
                    names.join(", ")
                },
            });
        }
        Self::new(
            available
                .into_iter()
                .filter(|plugin| enabled.iter().any(|id| id == plugin.id()))
                .collect(),
        )
    }

    pub fn plugins(&self) -> impl Iterator<Item = &Arc<dyn Plugin>> + '_ {
        self.plugins.iter().map(|plugin| &plugin.plugin)
    }

    pub fn ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.plugins.iter().map(|plugin| plugin.id)
    }

    pub fn routes(&self) -> impl Iterator<Item = (&'static str, Routes)> + '_ {
        self.plugins
            .iter()
            .map(|plugin| (plugin.id, plugin.routes.clone()))
    }

    pub fn navigation(&self) -> Vec<(&'static str, NavEntry)> {
        self.plugins
            .iter()
            .flat_map(|plugin| plugin.nav.iter().map(|entry| (plugin.id, *entry)))
            .collect()
    }

    pub fn catalogue(&self) -> Catalogue {
        Catalogue::new(
            self.plugins
                .iter()
                .flat_map(|plugin| plugin.permissions.iter().copied()),
            self.plugins
                .iter()
                .flat_map(|plugin| plugin.scoped.iter().copied()),
        )
    }

    pub fn jobs(&self) -> Vec<JobHandler> {
        self.plugins
            .iter()
            .flat_map(|plugin| plugin.jobs.iter().cloned())
            .collect()
    }

    pub fn subscriptions(&self) -> Vec<Subscription> {
        self.plugins
            .iter()
            .flat_map(|plugin| plugin.subscriptions.iter().cloned())
            .collect()
    }
}

fn register(plugin: Arc<dyn Plugin>) -> Result<Registered, RegistryError> {
    let id = plugin.id();
    check_id(id)?;
    let declared = check_permissions(id, plugin.permissions())?;
    let scoped = plugin.scoped_permissions();
    for &permission in scoped {
        if !declared.contains(&permission) {
            return Err(RegistryError::UndeclaredPermission {
                plugin: id,
                permission,
                place: "scoped_permissions",
            });
        }
    }
    let routes = plugin.routes();
    for route in routes.iter() {
        if !route.path().starts_with('/') {
            return Err(RegistryError::InvalidPath {
                plugin: id,
                path: route.path(),
            });
        }
        check_declared(id, &declared, route.permission(), route.path())?;
    }
    let nav = plugin.nav();
    for entry in nav {
        check_declared(id, &declared, entry.permission, entry.path)?;
    }
    let jobs = plugin.jobs();
    for job in &jobs {
        if !is_owned_name(id, job.kind()) {
            return Err(RegistryError::ForeignJobKind {
                plugin: id,
                kind: job.kind(),
            });
        }
    }
    let subscriptions = plugin.subscriptions();
    for subscription in &subscriptions {
        if !is_owned_name(id, subscription.subscriber()) {
            return Err(RegistryError::ForeignSubscriber {
                plugin: id,
                subscriber: subscription.subscriber(),
            });
        }
    }
    check_policies(id, plugin.policies())?;
    Ok(Registered {
        id,
        permissions: plugin.permissions(),
        scoped,
        routes,
        nav,
        jobs,
        subscriptions,
        plugin,
    })
}

fn check_policies(plugin: &'static str, policies: &[PolicyField]) -> Result<(), RegistryError> {
    let mut keys = BTreeSet::new();
    for field in policies {
        let key = field.key;
        if !is_owned_name(plugin, key) {
            return Err(RegistryError::ForeignPolicy { plugin, key });
        }
        if !keys.insert(key) {
            return Err(RegistryError::DuplicatePolicy { plugin, key });
        }
        if let Some(defect) = field.defect() {
            return Err(RegistryError::InvalidPolicy {
                plugin,
                key,
                defect,
            });
        }
    }
    Ok(())
}

fn check_id(id: &'static str) -> Result<(), RegistryError> {
    let mut chars = id.chars();
    let well_formed = chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if !well_formed {
        return Err(RegistryError::InvalidId { id });
    }
    if RESERVED_IDS.contains(&id) {
        return Err(RegistryError::ReservedId { id });
    }
    Ok(())
}

fn check_permissions(
    id: &'static str,
    permissions: &'static [Permission],
) -> Result<BTreeSet<Permission>, RegistryError> {
    permissions
        .iter()
        .map(|&permission| {
            if is_owned_name(id, permission.name()) {
                Ok(permission)
            } else {
                Err(RegistryError::ForeignPermission {
                    plugin: id,
                    permission,
                })
            }
        })
        .collect()
}

fn check_declared(
    plugin: &'static str,
    declared: &BTreeSet<Permission>,
    permission: Permission,
    place: &'static str,
) -> Result<(), RegistryError> {
    if declared.contains(&permission) || Permission::HOST.contains(&permission) {
        Ok(())
    } else {
        Err(RegistryError::UndeclaredPermission {
            plugin,
            permission,
            place,
        })
    }
}

fn is_owned_name(id: &str, name: &str) -> bool {
    name.split_once('.')
        .is_some_and(|(owner, action)| owner == id && !action.is_empty())
}
