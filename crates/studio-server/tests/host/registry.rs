use axum::routing::get;
use studio_plugin::{Permission, Plugin, Routes};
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
