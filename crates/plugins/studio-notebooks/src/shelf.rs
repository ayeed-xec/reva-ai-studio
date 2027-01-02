use std::collections::HashMap;
use std::fmt;
use std::num::NonZeroU32;

use async_trait::async_trait;
use studio_ports::blobs::BlobKey;
use studio_ports::datasets::DatasetSlug;
use studio_ports::value::InvalidValue;
use time::OffsetDateTime;
use uuid::Uuid;

#[async_trait]
pub trait LabShelf: Send + Sync {
    async fn open_lab(
        &self,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<Option<LabNotebook>, ShelfError>;

    async fn open_lab_for(
        &self,
        lab: Uuid,
        _batches: &[Uuid],
        now: OffsetDateTime,
    ) -> Result<Option<LabNotebook>, ShelfError> {
        self.open_lab(lab, now).await
    }

    async fn batches_taking(&self, lab: Uuid) -> Result<Vec<Uuid>, ShelfError>;

    async fn class_gpu(&self, now: OffsetDateTime) -> Result<ClassGpu, ShelfError>;

    async fn lab_plan(
        &self,
        _lab: Uuid,
        _batches: &[Uuid],
        _now: OffsetDateTime,
    ) -> Result<Option<LabPlan>, ShelfError> {
        Ok(None)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabPlan {
    pub version: i32,
    pub assignment: Option<Uuid>,
    pub due_at: Option<OffsetDateTime>,
    pub experiments: Vec<PlannedSection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedSection {
    pub experiment: Uuid,
    pub position: i32,
    pub title: String,
    pub aim: String,
    pub instructions: String,
    pub gpu: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassGpu {
    pub shares: Vec<GpuShare>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuShare {
    pub name: String,
    pub size_gb: u16,
    pub free: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabNotebook {
    pub code: LabCode,
    pub title: String,
    pub runs_on: RunsOn,
    pub files: BlobKey,
    pub grading_assignment: Option<Uuid>,
    pub datasets: Vec<DatasetSlug>,
    pub brief: LabBrief,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabBrief {
    pub objective: Option<String>,
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunsOn {
    Browser,
    Server { memory_mib: NonZeroU32 },
    Either { memory_mib: NonZeroU32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabCode(String);

impl LabCode {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        let well_formed = value
            .bytes()
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
            && value.len() <= 63
            && value
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if well_formed {
            Ok(Self(value))
        } else {
            Err(InvalidValue::new(
                "lab code",
                value,
                "it must be 1 to 63 lowercase letters, digits and hyphens, starting with a letter or digit",
            ))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LabCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the lab could not be read: {0}")]
pub struct ShelfError(pub String);

pub struct StockedShelf {
    plans: HashMap<Uuid, LabPlan>,
    labs: HashMap<Uuid, LabNotebook>,
    batches: HashMap<Uuid, Vec<Uuid>>,
    gpu: ClassGpu,
}

impl StockedShelf {
    pub fn new(labs: impl IntoIterator<Item = (Uuid, LabNotebook)>) -> Self {
        Self {
            plans: HashMap::new(),
            labs: labs.into_iter().collect(),
            batches: HashMap::new(),
            gpu: ClassGpu::default(),
        }
    }

    #[must_use]
    pub fn taken_by(mut self, lab: Uuid, batches: impl IntoIterator<Item = Uuid>) -> Self {
        self.batches.entry(lab).or_default().extend(batches);
        self
    }

    #[must_use]
    pub fn planned(mut self, lab: Uuid, plan: LabPlan) -> Self {
        self.plans.insert(lab, plan);
        self
    }

    #[must_use]
    pub fn with_gpu(mut self, gpu: ClassGpu) -> Self {
        self.gpu = gpu;
        self
    }
}

#[async_trait]
impl LabShelf for StockedShelf {
    async fn open_lab(
        &self,
        lab: Uuid,
        _now: OffsetDateTime,
    ) -> Result<Option<LabNotebook>, ShelfError> {
        Ok(self.labs.get(&lab).cloned())
    }

    async fn batches_taking(&self, lab: Uuid) -> Result<Vec<Uuid>, ShelfError> {
        Ok(self.batches.get(&lab).cloned().unwrap_or_default())
    }

    async fn class_gpu(&self, _now: OffsetDateTime) -> Result<ClassGpu, ShelfError> {
        Ok(self.gpu.clone())
    }

    async fn lab_plan(
        &self,
        lab: Uuid,
        _batches: &[Uuid],
        _now: OffsetDateTime,
    ) -> Result<Option<LabPlan>, ShelfError> {
        Ok(self.plans.get(&lab).cloned())
    }
}
