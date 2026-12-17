use serde::Serialize;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::store;

const RECENT_RUNS: i64 = 30;
const LATE_AFTER: Duration = Duration::hours(26);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "admin_backup_outcome", rename_all = "lowercase")]
pub(crate) enum Outcome {
    Succeeded,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct BackupRun {
    pub(crate) id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) finished_at: OffsetDateTime,
    pub(crate) outcome: Outcome,
    pub(crate) archive_name: Option<String>,
    pub(crate) size_bytes: Option<i64>,
    pub(crate) table_count: Option<i32>,
    pub(crate) file_count: Option<i32>,
    pub(crate) error: Option<String>,
    pub(crate) archive_removed: bool,
    pub(crate) copy: Option<Outcome>,
    pub(crate) copy_error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum BackupState {
    Fresh,
    Stale,
    Failed,
    Never,
}

impl BackupState {
    fn warning(self) -> Option<&'static str> {
        match self {
            Self::Fresh => None,
            Self::Stale => Some(
                "The newest successful backup is more than 26 hours old, so last night's backup did not run or did not finish",
            ),
            Self::Failed => {
                Some("The last backup failed, so the studio's newest data is not backed up")
            }
            Self::Never => Some("No successful backup has been recorded yet"),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Backups {
    state: BackupState,
    warning: Option<&'static str>,
    last_success: Option<BackupRun>,
    runs: Vec<BackupRun>,
}

fn judge(
    newest: Option<&BackupRun>,
    last_success: Option<&BackupRun>,
    now: OffsetDateTime,
) -> BackupState {
    if newest.is_some_and(|run| run.outcome == Outcome::Failed) {
        return BackupState::Failed;
    }
    match last_success {
        None => BackupState::Never,
        Some(run) if now - run.finished_at > LATE_AFTER => BackupState::Stale,
        Some(_) => BackupState::Fresh,
    }
}

pub(crate) async fn read(pool: &PgPool, now: OffsetDateTime) -> Result<Backups, sqlx::Error> {
    let runs = store::backup_runs(pool, RECENT_RUNS).await?;
    let last_success = store::last_successful_backup(pool).await?;
    let state = judge(runs.first(), last_success.as_ref(), now);
    Ok(Backups {
        state,
        warning: state.warning(),
        last_success,
        runs,
    })
}
