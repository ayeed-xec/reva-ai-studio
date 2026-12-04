use std::collections::BTreeSet;

use studio_compute::names::Namespace;
use studio_compute::provider::ComputeError;

pub struct AllowedNamespaces(BTreeSet<Namespace>);

#[derive(Debug, Clone, Copy)]
pub struct Admitted<'a>(&'a Namespace);

impl AllowedNamespaces {
    pub fn new(namespaces: impl IntoIterator<Item = Namespace>) -> Self {
        Self(namespaces.into_iter().collect())
    }

    pub fn iter(&self) -> impl Iterator<Item = &Namespace> {
        self.0.iter()
    }

    pub fn admit<'a>(&self, namespace: &'a Namespace) -> Result<Admitted<'a>, ComputeError> {
        if self.0.contains(namespace) {
            Ok(Admitted(namespace))
        } else {
            Err(ComputeError::NamespaceNotAllowed(namespace.clone()))
        }
    }
}

impl<'a> Admitted<'a> {
    pub fn namespace(self) -> &'a Namespace {
        self.0
    }
}
