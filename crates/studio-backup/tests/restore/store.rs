use std::collections::BTreeMap;
use std::error::Error;

use sqlx::{Connection, PgConnection, PgPool};

pub async fn seed(url: &str, audit_events: i32, jobs: i32) -> Result<(), Box<dyn Error>> {
    let mut connection = PgConnection::connect(url).await?;
    sqlx::query(
        "INSERT INTO audit_events (id, request_id, method, path, created_at, updated_at)
         SELECT gen_random_uuid(), 'request-' || n, 'POST', '/api/labs', now(), now()
         FROM generate_series(1, $1) AS n",
    )
    .bind(audit_events)
    .execute(&mut connection)
    .await?;
    sqlx::query(
        "INSERT INTO jobs (id, kind, idempotency_key, payload, max_attempts, run_at, created_at, updated_at)
         SELECT gen_random_uuid(), 'grade', 'key-' || n, '{}'::jsonb, 3, now(), now(), now()
         FROM generate_series(1, $1) AS n",
    )
    .bind(jobs)
    .execute(&mut connection)
    .await?;
    connection.close().await?;
    Ok(())
}

pub async fn counts(url: &str) -> Result<BTreeMap<String, i64>, Box<dyn Error>> {
    let mut connection = PgConnection::connect(url).await?;
    let tables = sqlx::query_scalar::<_, String>(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE'",
    )
    .fetch_all(&mut connection)
    .await?;
    let mut counts = BTreeMap::new();
    for table in tables {
        let rows = sqlx::query_scalar::<_, i64>(&format!(r#"SELECT count(*) FROM "{table}""#))
            .fetch_one(&mut connection)
            .await?;
        counts.insert(table, rows);
    }
    connection.close().await?;
    Ok(counts)
}

pub async fn create_database(admin_url: &str, name: &str) -> Result<(), Box<dyn Error>> {
    let mut connection = PgConnection::connect(admin_url).await?;
    sqlx::query(&format!(r#"CREATE DATABASE "{name}""#))
        .execute(&mut connection)
        .await?;
    connection.close().await?;
    Ok(())
}

pub async fn drop_database(admin_url: &str, name: &str) -> Result<(), Box<dyn Error>> {
    let mut connection = PgConnection::connect(admin_url).await?;
    sqlx::query(&format!(r#"DROP DATABASE IF EXISTS "{name}" WITH (FORCE)"#))
        .execute(&mut connection)
        .await?;
    connection.close().await?;
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
pub struct RecordedRun {
    pub outcome: String,
    pub archive_name: Option<String>,
    pub size_bytes: Option<i64>,
    pub sha256: Option<String>,
    pub table_count: Option<i32>,
    pub file_count: Option<i32>,
    pub error: Option<String>,
    pub removed: bool,
    pub copy_outcome: Option<String>,
    pub copy_error: Option<String>,
    pub took_no_negative_time: bool,
}

pub async fn runs(url: &str) -> Result<Vec<RecordedRun>, Box<dyn Error>> {
    let mut connection = PgConnection::connect(url).await?;
    let runs = sqlx::query_as::<_, RecordedRun>(
        "SELECT outcome::text AS outcome, archive_name, size_bytes, sha256, table_count,
                file_count, error, archive_removed_at IS NOT NULL AS removed,
                copy_outcome::text AS copy_outcome, copy_error,
                finished_at >= started_at AS took_no_negative_time
         FROM admin_backup_runs ORDER BY finished_at, id",
    )
    .fetch_all(&mut connection)
    .await?;
    connection.close().await?;
    Ok(runs)
}

pub async fn backup_tables_and_grants(pool: &PgPool) -> Result<(i64, i64), Box<dyn Error>> {
    Ok(sqlx::query_as::<_, (i64, i64)>(
        "SELECT (SELECT count(*) FROM information_schema.tables WHERE table_name = 'admin_backup_runs'),
                (SELECT count(*) FROM role_permissions
                 JOIN roles ON roles.id = role_permissions.role_id
                 WHERE roles.key = 'admin' AND permission = 'admin.view_backups')",
    )
    .fetch_one(pool)
    .await?)
}
