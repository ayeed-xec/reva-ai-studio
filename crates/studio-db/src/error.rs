#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database query failed: {0}")]
    Query(#[from] sqlx::Error),
    #[error("database migration failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("column {column} holds a value outside the range the server accepts")]
    OutOfRange { column: &'static str },
    #[error(
        "job {kind} with key {key} was enqueued by another transaction at the same moment; enqueue it again"
    )]
    EnqueueRace { kind: String, key: String },
    #[error("set DATABASE_URL to a Postgres server on which tests may create and drop databases")]
    TestDatabaseUnset,
}
