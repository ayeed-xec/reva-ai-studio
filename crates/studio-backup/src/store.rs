use std::collections::BTreeMap;

use sqlx::{Connection, PgConnection};

use crate::error::BackupError;

pub async fn connect(url: &str) -> Result<PgConnection, BackupError> {
    Ok(PgConnection::connect(url).await?)
}

pub async fn begin_snapshot(connection: &mut PgConnection) -> Result<String, BackupError> {
    sqlx::query("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *connection)
        .await?;
    Ok(
        sqlx::query_scalar::<_, String>("SELECT pg_export_snapshot()")
            .fetch_one(connection)
            .await?,
    )
}

pub async fn end_snapshot(connection: &mut PgConnection) -> Result<(), BackupError> {
    sqlx::query("ROLLBACK").execute(connection).await?;
    Ok(())
}

async fn table_names(connection: &mut PgConnection) -> Result<Vec<String>, BackupError> {
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY table_name",
    )
    .fetch_all(connection)
    .await?)
}

pub async fn table_count(connection: &mut PgConnection) -> Result<usize, BackupError> {
    Ok(table_names(connection).await?.len())
}

pub async fn row_counts(
    connection: &mut PgConnection,
) -> Result<BTreeMap<String, u64>, BackupError> {
    let mut counts = BTreeMap::new();
    for table in table_names(connection).await? {
        let quoted = table.replace('"', "\"\"");
        let rows = sqlx::query_scalar::<_, i64>(&format!(r#"SELECT count(*) FROM "{quoted}""#))
            .fetch_one(&mut *connection)
            .await?;
        let rows = u64::try_from(rows)
            .map_err(|_| BackupError::Archive(format!("table {table} reports a negative count")))?;
        counts.insert(table, rows);
    }
    Ok(counts)
}

pub async fn migration_version(connection: &mut PgConnection) -> Result<i64, BackupError> {
    sqlx::query_scalar::<_, Option<i64>>("SELECT max(version) FROM _sqlx_migrations WHERE success")
        .fetch_one(connection)
        .await?
        .ok_or_else(|| BackupError::Archive("the database has no applied migrations".to_owned()))
}
