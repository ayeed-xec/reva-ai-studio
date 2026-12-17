use sqlx::Connection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::BackupError;
use crate::store;

const ERROR_CHARACTERS: usize = 2000;

pub struct Archived {
    pub name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub tables: usize,
    pub files: usize,
    pub copy: Option<Result<(), String>>,
}

pub struct Run<'a> {
    pub started: OffsetDateTime,
    pub finished: OffsetDateTime,
    pub result: Result<&'a Archived, String>,
}

fn count(value: usize) -> Result<i32, BackupError> {
    i32::try_from(value).map_err(|_| BackupError::Task(format!("{value} is too many to record")))
}

fn shortened(error: &str) -> String {
    error.chars().take(ERROR_CHARACTERS).collect()
}

pub async fn run(database_url: &str, run: &Run<'_>) -> Result<(), BackupError> {
    let insert = sqlx::query(
        "INSERT INTO backup_runs
             (id, started_at, finished_at, outcome, archive_name, size_bytes, sha256,
              table_count, file_count, error, copy_outcome, copy_error)
         VALUES ($1, $2, $3, $4::backup_outcome, $5, $6, $7, $8, $9, $10, $11::backup_outcome, $12)",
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
    let mut connection = store::connect(database_url).await?;
    insert.execute(&mut connection).await?;
    connection.close().await?;
    Ok(())
}

pub async fn removed(
    database_url: &str,
    names: &[String],
    at: OffsetDateTime,
) -> Result<(), BackupError> {
    if names.is_empty() {
        return Ok(());
    }
    let mut connection = store::connect(database_url).await?;
    sqlx::query(
        "UPDATE backup_runs SET archive_removed_at = $1
         WHERE archive_name = ANY($2) AND archive_removed_at IS NULL",
    )
    .bind(at)
    .bind(names)
    .execute(&mut connection)
    .await?;
    connection.close().await?;
    Ok(())
}
