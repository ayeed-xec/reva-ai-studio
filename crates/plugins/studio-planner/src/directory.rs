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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: Uuid,
    pub name: String,
    pub roll_number: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub since: OffsetDateTime,
    pub until: OffsetDateTime,
    pub recent_since: OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Activity {
    pub user: Uuid,
    pub last_saved_at: Option<OffsetDateTime>,
    pub checks_run: u32,
    pub failed_recently: u32,
    pub last_check_at: Option<OffsetDateTime>,
    pub submitted: bool,
    pub gpu_minutes: u32,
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

    async fn names(
        &self,
        pool: &PgPool,
        users: &[Uuid],
    ) -> Result<Vec<(Uuid, String)>, sqlx::Error>;

    async fn setting(&self, pool: &PgPool, name: &str) -> Result<Option<Value>, sqlx::Error>;

    async fn save_setting(
        &self,
        pool: &PgPool,
        name: &str,
        value: Value,
        actor: Uuid,
        now: OffsetDateTime,
    ) -> Result<(), sqlx::Error>;

    async fn people(
        &self,
        pool: &PgPool,
        cohort: Uuid,
        users: &[Uuid],
    ) -> Result<Vec<Person>, sqlx::Error>;

    async fn activity(
        &self,
        pool: &PgPool,
        lab: Uuid,
        users: &[Uuid],
        window: Window,
    ) -> Result<Vec<Activity>, sqlx::Error>;
}
