use std::collections::BTreeMap;

use sqlx::{Connection, PgConnection};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::BackupError;
use crate::record::Run;

const ERROR_CHARACTERS: usize = 2000;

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

fn count(value: usize) -> Result<i32, BackupError> {
    i32::try_from(value).map_err(|_| BackupError::Task(format!("{value} is too many to record")))
}

fn shortened(error: &str) -> String {
    error.chars().take(ERROR_CHARACTERS).collect()
}

pub async fn record_run(database_url: &str, run: &Run<'_>) -> Result<(), BackupError> {
    let insert = sqlx::query(
        "INSERT INTO admin_backup_runs
             (id, started_at, finished_at, outcome, archive_name, size_bytes, sha256,
              table_count, file_count, error, copy_outcome, copy_error)
         VALUES ($1, $2, $3, $4::admin_backup_outcome, $5, $6, $7, $8, $9, $10, $11::admin_backup_outcome, $12)",
    )
    .bind(Uuid::now_v7())
    .bind(run.started)
    .bind(run.finished);
    let insert = match &run.result {
        Ok(archived) => {
            let size = i64::try_from(archived.size_bytes).map_err(|_| {
                BackupError::Task(format!(
                    "{} bytes is too large to record",
                    archived.size_bytes
                ))
            })?;
            let copy_error = match &archived.copy {
                Some(Err(error)) => Some(shortened(error)),
                _ => None,
            };
            insert
                .bind("succeeded")
                .bind(Some(archived.name.as_str()))
                .bind(Some(size))
                .bind(Some(archived.sha256.as_str()))
                .bind(Some(count(archived.tables)?))
                .bind(Some(count(archived.files)?))
                .bind(None::<String>)
                .bind(
                    archived
                        .copy
                        .as_ref()
                        .map(|copy| if copy.is_ok() { "succeeded" } else { "failed" }),
                )
                .bind(copy_error)
        }
        Err(error) => insert
            .bind("failed")
            .bind(None::<&str>)
            .bind(None::<i64>)
            .bind(None::<&str>)
            .bind(None::<i32>)
            .bind(None::<i32>)
            .bind(Some(shortened(error)))
            .bind(None::<&str>)
            .bind(None::<String>),
    };
    let mut connection = connect(database_url).await?;
    insert.execute(&mut connection).await?;
    connection.close().await?;
    Ok(())
}

pub async fn mark_removed(
    database_url: &str,
    names: &[String],
    at: OffsetDateTime,
) -> Result<(), BackupError> {
    if names.is_empty() {
        return Ok(());
    }
    let mut connection = connect(database_url).await?;
    sqlx::query(
        "UPDATE admin_backup_runs SET archive_removed_at = $1
         WHERE archive_name = ANY($2) AND archive_removed_at IS NULL",
    )
    .bind(at)
    .bind(names)
    .execute(&mut connection)
    .await?;
    connection.close().await?;
    Ok(())
}
