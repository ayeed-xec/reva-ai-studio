use std::fmt;

use serde::Serialize;
use studio_compute::names::WorkloadName;
use studio_ports::value::InvalidValue;
use uuid::Uuid;

use crate::domain::ArtefactKind;

const WORKLOAD_PREFIX: &str = "finetune-";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub(crate) struct RunId(Uuid);

impl RunId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    pub(crate) fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Uuid::parse_str(text).ok().map(Self)
    }

    pub(crate) fn as_uuid(self) -> Uuid {
        self.0
    }

    pub(crate) fn workload_name(self) -> Result<WorkloadName, InvalidValue> {
        WorkloadName::new(format!("{WORKLOAD_PREFIX}{}", self.0.simple()))
    }

    pub(crate) fn output(self, artefact_root: &str) -> String {
        format!("{artefact_root}/{}", self.0)
    }

    pub(crate) fn artefact(self, artefact_root: &str, kind: ArtefactKind) -> String {
        format!("{}/{}", self.output(artefact_root), kind.directory())
    }
}

impl fmt::Display for RunId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}
