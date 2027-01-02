use async_trait::async_trait;
use sqlx::PgPool;
use studio_notebooks::{ClassGpu, LabNotebook, LabPlan, LabShelf, ShelfError};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::store;

pub struct PgLabShelf {
    pool: PgPool,
}

impl PgLabShelf {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl LabShelf for PgLabShelf {
    async fn open_lab(
        &self,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<Option<LabNotebook>, ShelfError> {
        store::open_notebook(&self.pool, lab, &[], now).await
    }

    async fn open_lab_for(
        &self,
        lab: Uuid,
        batches: &[Uuid],
        now: OffsetDateTime,
    ) -> Result<Option<LabNotebook>, ShelfError> {
        store::open_notebook(&self.pool, lab, batches, now).await
    }

    async fn batches_taking(&self, lab: Uuid) -> Result<Vec<Uuid>, ShelfError> {
        store::batches_taking(&self.pool, lab).await
    }

    async fn class_gpu(&self, now: OffsetDateTime) -> Result<ClassGpu, ShelfError> {
        store::class_gpu(&self.pool, now).await
    }

    async fn lab_plan(
        &self,
        lab: Uuid,
        batches: &[Uuid],
        now: OffsetDateTime,
    ) -> Result<Option<LabPlan>, ShelfError> {
        store::lab_plan(&self.pool, lab, batches, now).await
    }
}
