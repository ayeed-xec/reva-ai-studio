use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) struct AccountRow {
    pub(crate) username: String,
    pub(crate) connected_at: OffsetDateTime,
}

pub(crate) struct ImportRow {
    pub(crate) id: Uuid,
    pub(crate) owner_id: Uuid,
    pub(crate) reference: String,
    pub(crate) title: String,
    pub(crate) licence: Option<String>,
    pub(crate) bytes: i64,
    pub(crate) in_notebook: bool,
    pub(crate) status: String,
    pub(crate) message: Option<String>,
    pub(crate) received_bytes: i64,
    pub(crate) dataset_id: Option<Uuid>,
    pub(crate) dataset_slug: Option<String>,
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) struct NewImport<'a> {
    pub(crate) id: Uuid,
    pub(crate) owner: Uuid,
    pub(crate) reference: &'a str,
    pub(crate) title: &'a str,
    pub(crate) licence: Option<&'a str>,
    pub(crate) bytes: i64,
    pub(crate) in_notebook: bool,
    pub(crate) at: OffsetDateTime,
}

pub(crate) struct RunRow {
    pub(crate) id: Uuid,
    pub(crate) owner_id: Uuid,
    pub(crate) lab_id: Uuid,
    pub(crate) lab_title: String,
    pub(crate) kernel: String,
    pub(crate) url: String,
    pub(crate) version: Option<i32>,
    pub(crate) sources: Vec<String>,
    pub(crate) gpu: bool,
    pub(crate) internet: bool,
    pub(crate) status: String,
    pub(crate) failure: Option<String>,
    pub(crate) checked_at: OffsetDateTime,
    pub(crate) output_status: String,
    pub(crate) output_message: Option<String>,
    pub(crate) output_files: i32,
    pub(crate) output_bytes: i64,
    pub(crate) output_folder: Option<String>,
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) struct NewRun<'a> {
    pub(crate) id: Uuid,
    pub(crate) owner: Uuid,
    pub(crate) lab: Uuid,
    pub(crate) lab_title: &'a str,
    pub(crate) kernel: &'a str,
    pub(crate) url: &'a str,
    pub(crate) version: Option<i32>,
    pub(crate) sources: &'a [String],
    pub(crate) gpu: bool,
    pub(crate) internet: bool,
    pub(crate) at: OffsetDateTime,
}

pub(crate) struct OutputRow {
    pub(crate) path: String,
    pub(crate) blob_key: String,
    pub(crate) bytes: i64,
}

pub(crate) async fn account(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Option<AccountRow>, sqlx::Error> {
    sqlx::query_as!(
        AccountRow,
        "SELECT username, connected_at FROM kaggle_accounts WHERE owner_id = $1",
        owner,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn save_account(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    username: &str,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO kaggle_accounts (owner_id, username, connected_at) VALUES ($1, $2, $3)
         ON CONFLICT (owner_id) DO UPDATE SET username = $2, connected_at = $3",
        owner,
        username,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn delete_account(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM kaggle_accounts WHERE owner_id = $1", owner)
        .execute(executor)
        .await
        .map(drop)
}

pub(crate) async fn insert_import(
    executor: impl PgExecutor<'_>,
    import: &NewImport<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO kaggle_imports (id, owner_id, ref, title, licence, bytes, in_notebook,
                                     status, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'waiting', $8, $8)",
        import.id,
        import.owner,
        import.reference,
        import.title,
        import.licence,
        import.bytes,
        import.in_notebook,
        import.at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn import(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<ImportRow>, sqlx::Error> {
    sqlx::query_as!(
        ImportRow,
        r#"SELECT id, owner_id, ref AS reference, title, licence, bytes, in_notebook, status, message,
                  received_bytes, dataset_id, dataset_slug, created_at
           FROM kaggle_imports WHERE id = $1"#,
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn imports_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<ImportRow>, sqlx::Error> {
    sqlx::query_as!(
        ImportRow,
        r#"SELECT id, owner_id, ref AS reference, title, licence, bytes, in_notebook, status, message,
                  received_bytes, dataset_id, dataset_slug, created_at
           FROM kaggle_imports WHERE owner_id = $1
           ORDER BY created_at DESC, id DESC LIMIT 20"#,
        owner,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn done_imports(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    ids: &[Uuid],
) -> Result<Vec<ImportRow>, sqlx::Error> {
    sqlx::query_as!(
        ImportRow,
        r#"SELECT id, owner_id, ref AS reference, title, licence, bytes, in_notebook, status, message,
                  received_bytes, dataset_id, dataset_slug, created_at
           FROM kaggle_imports
           WHERE owner_id = $1 AND id = ANY($2) AND status = 'done'
           ORDER BY created_at"#,
        owner,
        ids,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn set_import(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    status: &str,
    message: Option<&str>,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE kaggle_imports SET status = $2, message = COALESCE($3, message), updated_at = $4
         WHERE id = $1",
        id,
        status,
        message,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn received(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    bytes: i64,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE kaggle_imports SET received_bytes = $2, updated_at = $3 WHERE id = $1",
        id,
        bytes,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn finish_import(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    dataset: Uuid,
    slug: &str,
    message: &str,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE kaggle_imports
         SET status = 'done', message = $4, dataset_id = $2, dataset_slug = $3, updated_at = $5
         WHERE id = $1",
        id,
        dataset,
        slug,
        message,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn fail_import(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    message: &str,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE kaggle_imports SET status = 'failed', message = $2, updated_at = $3 WHERE id = $1",
        id,
        message,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn insert_run(
    executor: impl PgExecutor<'_>,
    run: &NewRun<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO kaggle_runs (id, owner_id, lab_id, lab_title, kernel, url, version, sources,
                                  gpu, internet, status, checked_at, output_status,
                                  created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'queued', $11, 'none', $11, $11)",
        run.id,
        run.owner,
        run.lab,
        run.lab_title,
        run.kernel,
        run.url,
        run.version,
        run.sources,
        run.gpu,
        run.internet,
        run.at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn run(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<RunRow>, sqlx::Error> {
    sqlx::query_as!(
        RunRow,
        "SELECT id, owner_id, lab_id, lab_title, kernel, url, version, sources, gpu, internet,
                status, failure, checked_at, output_status, output_message, output_files,
                output_bytes, output_folder, created_at
         FROM kaggle_runs WHERE id = $1",
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn runs_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    lab: Option<Uuid>,
) -> Result<Vec<RunRow>, sqlx::Error> {
    sqlx::query_as!(
        RunRow,
        "SELECT id, owner_id, lab_id, lab_title, kernel, url, version, sources, gpu, internet,
                status, failure, checked_at, output_status, output_message, output_files,
                output_bytes, output_folder, created_at
         FROM kaggle_runs WHERE owner_id = $1 AND ($2::uuid IS NULL OR lab_id = $2)
         ORDER BY created_at DESC, id DESC LIMIT 20",
        owner,
        lab,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn set_status(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    status: &str,
    failure: Option<&str>,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE kaggle_runs SET status = $2, failure = $3, checked_at = $4, updated_at = $4
         WHERE id = $1",
        id,
        status,
        failure,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn checked(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE kaggle_runs SET checked_at = $2 WHERE id = $1",
        id,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn claim_output(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "UPDATE kaggle_runs SET output_status = 'waiting', output_message = NULL, updated_at = $2
         WHERE id = $1 AND output_status NOT IN ('waiting', 'pulling')",
        id,
        at,
    )
    .execute(executor)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn set_output(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    status: &str,
    message: Option<&str>,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE kaggle_runs SET output_status = $2, output_message = $3, updated_at = $4
         WHERE id = $1",
        id,
        status,
        message,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn finish_output(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    files: i32,
    bytes: i64,
    folder: Option<&str>,
    message: &str,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE kaggle_runs
         SET output_status = 'pulled', output_files = $2, output_bytes = $3,
             output_folder = $4, output_message = $5, updated_at = $6
         WHERE id = $1",
        id,
        files,
        bytes,
        folder,
        message,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn clear_outputs(
    executor: impl PgExecutor<'_>,
    run: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "DELETE FROM kaggle_run_files WHERE run_id = $1 RETURNING blob_key",
        run,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn insert_output(
    executor: impl PgExecutor<'_>,
    run: Uuid,
    path: &str,
    blob_key: &str,
    bytes: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO kaggle_run_files (run_id, path, blob_key, bytes) VALUES ($1, $2, $3, $4)
         ON CONFLICT (run_id, path) DO UPDATE SET blob_key = $3, bytes = $4",
        run,
        path,
        blob_key,
        bytes,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn outputs(
    executor: impl PgExecutor<'_>,
    run: Uuid,
) -> Result<Vec<OutputRow>, sqlx::Error> {
    sqlx::query_as!(
        OutputRow,
        "SELECT path, blob_key, bytes FROM kaggle_run_files WHERE run_id = $1 ORDER BY path",
        run,
    )
    .fetch_all(executor)
    .await
}
