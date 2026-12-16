use async_trait::async_trait;
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuExperiment {
    pub id: Uuid,
    pub minutes: u32,
    pub memory_mb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabFacts {
    pub title: String,
    pub published: bool,
    pub gpu_experiments: Vec<GpuExperiment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    pub students: Vec<Uuid>,
    pub enrolled: u32,
}

#[async_trait]
pub trait Directory: Send + Sync {
    async fn lab(
        &self,
        pool: &PgPool,
        lab: Uuid,
        version: i32,
    ) -> Result<Option<LabFacts>, sqlx::Error>;

    async fn batch(&self, pool: &PgPool, cohort: Uuid) -> Result<Batch, sqlx::Error>;

    async fn role_keys(
        &self,
        pool: &PgPool,
        user: Uuid,
        now: OffsetDateTime,
    ) -> Result<Vec<String>, sqlx::Error>;

    async fn teaches(&self, pool: &PgPool, user: Uuid, cohort: Uuid) -> Result<bool, sqlx::Error>;

    async fn assignment_cohort(
        &self,
        pool: &PgPool,
        assignment: Uuid,
    ) -> Result<Option<Uuid>, sqlx::Error>;

    async fn emails(&self, pool: &PgPool, users: &[Uuid]) -> Result<Vec<String>, sqlx::Error>;

    async fn setting(&self, pool: &PgPool, name: &str) -> Result<Option<Value>, sqlx::Error>;

    async fn save_setting(
        &self,
        pool: &PgPool,
        name: &str,
        value: Value,
        actor: Uuid,
        now: OffsetDateTime,
    ) -> Result<(), sqlx::Error>;
}
