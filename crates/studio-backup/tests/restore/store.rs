use std::collections::BTreeMap;
use std::error::Error;

use sqlx::{Connection, PgConnection};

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
