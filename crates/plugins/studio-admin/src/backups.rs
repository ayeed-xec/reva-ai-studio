use serde::Serialize;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const RECENT_RUNS: i64 = 30;
const LATE_AFTER: Duration = Duration::hours(26);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "backup_outcome", rename_all = "lowercase")]
pub(crate) enum Outcome {
    Succeeded,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct BackupRun {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    finished_at: OffsetDateTime,
    outcome: Outcome,
    archive_name: Option<String>,
    size_bytes: Option<i64>,
    table_count: Option<i32>,
    file_count: Option<i32>,
    error: Option<String>,
    archive_removed: bool,
    copy: Option<Outcome>,
    copy_error: Option<String>,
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
    let runs = sqlx::query_as!(
        BackupRun,
        r#"SELECT id, started_at, finished_at, outcome AS "outcome: Outcome", archive_name,
                  size_bytes, table_count, file_count, error,
                  archive_removed_at IS NOT NULL AS "archive_removed!",
                  copy_outcome AS "copy: Outcome", copy_error
           FROM backup_runs
           ORDER BY finished_at DESC, id DESC
           LIMIT $1"#,
        RECENT_RUNS,
    )
    .fetch_all(pool)
    .await?;
    let last_success = sqlx::query_as!(
        BackupRun,
        r#"SELECT id, started_at, finished_at, outcome AS "outcome: Outcome", archive_name,
                  size_bytes, table_count, file_count, error,
                  archive_removed_at IS NOT NULL AS "archive_removed!",
                  copy_outcome AS "copy: Outcome", copy_error
           FROM backup_runs
           WHERE outcome = 'succeeded'
           ORDER BY finished_at DESC, id DESC
           LIMIT 1"#,
    )
    .fetch_optional(pool)
    .await?;
    let state = judge(runs.first(), last_success.as_ref(), now);
    Ok(Backups {
        state,
        warning: state.warning(),
        last_success,
        runs,
    })
}
