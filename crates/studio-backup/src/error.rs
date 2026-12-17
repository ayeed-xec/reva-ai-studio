use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("{0}")]
    Usage(String),
    #[error("{path}: {message}")]
    Config { path: PathBuf, message: String },
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("{0} is not a usable database URL")]
    DatabaseUrl(String),
    #[error("{tool} failed: {detail}")]
    Tool { tool: &'static str, detail: String },
    #[error("{0}")]
    NotEmpty(String),
    #[error("the archive cannot be used: {0}")]
    Archive(String),
    #[error("the restored copy does not match the manifest:\n{}", .0.join("\n"))]
    Mismatch(Vec<String>),
    #[error("{0}")]
    Task(String),
    #[error("the copy has sha256 {found} but the archive has {expected}, so the copy was removed")]
    CopyMismatch { expected: String, found: String },
    #[error("{archive} was written, but it could not be copied to {directory}: {detail}")]
    Copy {
        archive: PathBuf,
        directory: PathBuf,
        detail: String,
    },
    #[error(transparent)]
    Secrets(#[from] studio_auth::sealed::SecretStoreError),
}

impl BackupError {
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
