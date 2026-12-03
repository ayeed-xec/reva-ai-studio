use std::convert::Infallible;

use axum::routing::get;
use studio_plugin::events::SampleSignalled;
use studio_plugin::{Permission, Plugin, PolicyField, Routes, Subscription};
use studio_sample::Sample;
use studio_server::registry::{Registry, RegistryError};

const OPEN_LAB: Permission = Permission::new("labs.open");
const PUBLISH_LAB: Permission = Permission::new("labs.publish");

struct Fake {
    id: &'static str,
    permissions: &'static [Permission],
    route_permission: Option<Permission>,
}

impl Plugin for Fake {
    fn id(&self) -> &'static str {
        self.id
    }

    fn permissions(&self) -> &'static [Permission] {
        self.permissions
    }

    fn routes(&self) -> Routes {
        match self.route_permission {
            Some(permission) => Routes::new().route("/labs", permission, get(|| async {})),
            None => Routes::new(),
        }
    }
}

fn named(id: &'static str) -> Box<dyn Plugin> {
    Box::new(Fake {
        id,
        permissions: &[],
        route_permission: None,
    })
}

fn rejection(plugins: Vec<Box<dyn Plugin>>) -> Option<RegistryError> {
    Registry::new(plugins).err()
}

#[test]
fn refuses_two_plugins_with_one_id() {
    assert_eq!(
        rejection(vec![named("labs"), named("labs")]),
        Some(RegistryError::DuplicateId { id: "labs" })
    );
}

#[test]
fn refuses_an_id_that_cannot_be_a_path_segment_and_table_prefix() {
    assert_eq!(
        rejection(vec![named("Labs-2")]),
        Some(RegistryError::InvalidId { id: "Labs-2" })
    );
}

#[test]
fn refuses_an_id_reserved_for_the_host() {
    assert_eq!(
        rejection(vec![named("shell")]),
        Some(RegistryError::ReservedId { id: "shell" })
    );
}

#[test]
fn refuses_a_permission_named_for_another_plugin() {
    let plugin = Fake {
        id: "booking",
        permissions: &[OPEN_LAB],
        route_permission: None,
    };

    assert_eq!(
        rejection(vec![Box::new(plugin)]),
        Some(RegistryError::ForeignPermission {
            plugin: "booking",
            permission: OPEN_LAB
        })
    );
}

#[test]
fn refuses_a_route_whose_permission_the_plugin_did_not_declare() {
    let plugin = Fake {
        id: "labs",
        permissions: &[OPEN_LAB],
        route_permission: Some(PUBLISH_LAB),
    };

    assert_eq!(
        rejection(vec![Box::new(plugin)]),
        Some(RegistryError::UndeclaredPermission {
            plugin: "labs",
            permission: PUBLISH_LAB,
            place: "/labs"
        })
    );
}

#[test]
fn names_the_included_plugins_when_studio_toml_enables_an_unknown_one() {
    let error = Registry::enabled(vec![Box::new(Sample)], &["labs".to_owned()])
        .err()
        .map(|error| error.to_string());

    assert_eq!(
        error.as_deref(),
        Some(
            "studio.toml enables plugin labs, which this build does not include; it includes: sample"
        )
    );
}

#[test]
fn mounts_only_the_plugins_studio_toml_enables() -> Result<(), RegistryError> {
    let registry = Registry::enabled(vec![Box::new(Sample), named("labs")], &["labs".to_owned()])?;

    assert_eq!(registry.ids().collect::<Vec<_>>(), ["labs"]);
    Ok(())
}

struct Policed {
    policies: &'static [PolicyField],
    subscriber: &'static str,
}

impl Plugin for Policed {
    fn id(&self) -> &'static str {
        "datasets"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[]
    }

    fn routes(&self) -> Routes {
        Routes::new()
    }

    fn policies(&self) -> &'static [PolicyField] {
        self.policies
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        vec![Subscription::new(
            self.subscriber,
            |_event: SampleSignalled, _state| async { Ok::<(), Infallible>(()) },
        )]
    }
}

const SHARE: PolicyField = PolicyField::flag("datasets.share", "Share", "Share datasets.", true);
const FOREIGN: PolicyField = PolicyField::flag("kaggle.import", "Import", "Import.", true);
const TOO_BIG: PolicyField = PolicyField::number(
    "datasets.limit_mb",
    "Limit",
    "Space for each person.",
    (1, 100),
    500,
    "MB",
);

fn policed(policies: &'static [PolicyField], subscriber: &'static str) -> Option<RegistryError> {
    rejection(vec![Box::new(Policed {
        policies,
        subscriber,
    })])
}

#[test]
fn accepts_policies_and_reactions_named_for_the_plugin() {
    assert_eq!(policed(&[SHARE], "datasets.index"), None);
}

#[test]
fn refuses_a_policy_named_for_another_plugin_or_declared_twice() {
    assert_eq!(
        policed(&[FOREIGN], "datasets.index"),
        Some(RegistryError::ForeignPolicy {
            plugin: "datasets",
            key: "kaggle.import"
        })
    );
    assert_eq!(
        policed(&[SHARE, SHARE], "datasets.index"),
        Some(RegistryError::DuplicatePolicy {
            plugin: "datasets",
            key: "datasets.share"
        })
    );
}

#[test]
fn refuses_a_policy_whose_default_it_would_itself_refuse() {
    assert_eq!(
        policed(&[TOO_BIG], "datasets.index"),
        Some(RegistryError::InvalidPolicy {
            plugin: "datasets",
            key: "datasets.limit_mb",
            defect: "its default 500 is outside 1 to 100".to_owned(),
        })
    );
}

#[test]
fn refuses_a_reaction_named_for_another_plugin_so_its_switch_can_pause_it() {
    assert_eq!(
        policed(&[], "notebooks.index"),
        Some(RegistryError::ForeignSubscriber {
            plugin: "datasets",
            subscriber: "notebooks.index"
        })
    );
}
