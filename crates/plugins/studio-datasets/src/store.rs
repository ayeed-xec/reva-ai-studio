use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

const ONE_OPEN_REQUEST: &str = "datasets_storage_requests_one_open_idx";

pub(crate) struct EntryRow {
    pub(crate) id: Uuid,
    pub(crate) slug: String,
    pub(crate) owner_id: Uuid,
    pub(crate) kind: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) source: String,
    pub(crate) licence: Option<String>,
    pub(crate) personal_data: bool,
    pub(crate) hidden_at: Option<OffsetDateTime>,
    pub(crate) hidden_reason: Option<String>,
    pub(crate) created_at: OffsetDateTime,
    pub(crate) updated_at: OffsetDateTime,
    pub(crate) version: Option<i32>,
    pub(crate) bytes: Option<i64>,
    pub(crate) files: Option<i32>,
    pub(crate) format: Option<String>,
    pub(crate) in_notebook: bool,
    pub(crate) in_aidaptiv: bool,
}

pub(crate) struct MountRow {
    pub(crate) id: Uuid,
    pub(crate) slug: String,
    pub(crate) owner_id: Uuid,
    pub(crate) kind: String,
    pub(crate) hidden: bool,
    pub(crate) folder: String,
    pub(crate) version: i32,
    pub(crate) ready: bool,
}

pub(crate) struct SmallRow {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) version: i32,
    pub(crate) bytes: i64,
    pub(crate) folder: String,
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) struct VersionRow {
    pub(crate) version: i32,
    pub(crate) folder: String,
    pub(crate) bytes: i64,
    pub(crate) files: i32,
    pub(crate) format: String,
    pub(crate) origin: String,
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) struct AuditRow {
    pub(crate) actor_id: Option<Uuid>,
    pub(crate) action: String,
    pub(crate) reason: String,
    pub(crate) at: OffsetDateTime,
}

pub(crate) struct NewEntry<'a> {
    pub(crate) id: Uuid,
    pub(crate) slug: &'a str,
    pub(crate) owner: Uuid,
    pub(crate) kind: &'a str,
    pub(crate) name: &'a str,
    pub(crate) description: &'a str,
    pub(crate) source: &'a str,
    pub(crate) licence: Option<&'a str>,
    pub(crate) personal_data: bool,
    pub(crate) at: OffsetDateTime,
}

pub(crate) struct EntryChange<'a> {
    pub(crate) id: Uuid,
    pub(crate) kind: &'a str,
    pub(crate) name: &'a str,
    pub(crate) description: &'a str,
    pub(crate) source: &'a str,
    pub(crate) licence: Option<&'a str>,
    pub(crate) personal_data: bool,
    pub(crate) at: OffsetDateTime,
}

pub(crate) struct NewVersion<'a> {
    pub(crate) dataset: Uuid,
    pub(crate) version: i32,
    pub(crate) folder: &'a str,
    pub(crate) bytes: i64,
    pub(crate) files: i32,
    pub(crate) format: &'a str,
    pub(crate) origin: &'a str,
    pub(crate) by: Uuid,
    pub(crate) at: OffsetDateTime,
}

pub(crate) struct UploadRow {
    pub(crate) owner_id: Uuid,
    pub(crate) origin: String,
}

pub(crate) struct RequestRow {
    pub(crate) id: Uuid,
    pub(crate) owner_id: Uuid,
    pub(crate) requested_gib: i32,
    pub(crate) reason: String,
    pub(crate) status: String,
    pub(crate) granted_gib: Option<i32>,
    pub(crate) decision_note: Option<String>,
    pub(crate) created_at: OffsetDateTime,
    pub(crate) decided_at: Option<OffsetDateTime>,
}

pub(crate) struct PersonUsage {
    pub(crate) owner_id: Uuid,
    pub(crate) base_gib: i32,
    pub(crate) used: i64,
    pub(crate) datasets: i64,
    pub(crate) extra_gib: i64,
}

pub(crate) struct LinkRow {
    pub(crate) drive_owner: String,
    pub(crate) connected_at: OffsetDateTime,
}

pub(crate) struct PendingRow {
    pub(crate) owner_id: Uuid,
    pub(crate) verifier: String,
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) struct ImportRow {
    pub(crate) id: Uuid,
    pub(crate) owner_id: Uuid,
    pub(crate) item_id: String,
    pub(crate) item_name: String,
    pub(crate) dataset_id: Option<Uuid>,
    pub(crate) status: String,
    pub(crate) message: Option<String>,
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) async fn visible_candidates(
    executor: impl PgExecutor<'_>,
    viewer: Uuid,
) -> Result<Vec<EntryRow>, sqlx::Error> {
    sqlx::query_as!(
        EntryRow,
        r#"SELECT e.id, e.slug, e.owner_id, e.kind, e.name, e.description, e.source, e.licence,
                  e.personal_data, e.hidden_at, e.hidden_reason, e.created_at, e.updated_at,
                  v.version AS "version?", v.bytes AS "bytes?",
                  v.files AS "files?", v.format AS "format?",
                  EXISTS (SELECT 1 FROM datasets_in_notebooks n
                          WHERE n.dataset_id = e.id AND n.owner_id = $1) AS "in_notebook!",
                  EXISTS (SELECT 1 FROM datasets_in_aidaptiv a
                          WHERE a.dataset_id = e.id AND a.person_id = $1) AS "in_aidaptiv!"
           FROM datasets_entries e
           LEFT JOIN LATERAL (SELECT version, bytes, files, format FROM datasets_versions
                              WHERE dataset_id = e.id ORDER BY version DESC LIMIT 1) v ON true
           WHERE e.owner_id = $1 OR e.kind <> 'private'
           ORDER BY e.updated_at DESC, e.id"#,
        viewer,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn entry(
    executor: impl PgExecutor<'_>,
    viewer: Uuid,
    id: Uuid,
) -> Result<Option<EntryRow>, sqlx::Error> {
    sqlx::query_as!(
        EntryRow,
        r#"SELECT e.id, e.slug, e.owner_id, e.kind, e.name, e.description, e.source, e.licence,
                  e.personal_data, e.hidden_at, e.hidden_reason, e.created_at, e.updated_at,
                  v.version AS "version?", v.bytes AS "bytes?",
                  v.files AS "files?", v.format AS "format?",
                  EXISTS (SELECT 1 FROM datasets_in_notebooks n
                          WHERE n.dataset_id = e.id AND n.owner_id = $1) AS "in_notebook!",
                  EXISTS (SELECT 1 FROM datasets_in_aidaptiv a
                          WHERE a.dataset_id = e.id AND a.person_id = $1) AS "in_aidaptiv!"
           FROM datasets_entries e
           LEFT JOIN LATERAL (SELECT version, bytes, files, format FROM datasets_versions
                              WHERE dataset_id = e.id ORDER BY version DESC LIMIT 1) v ON true
           WHERE e.id = $2"#,
        viewer,
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn audiences(
    executor: impl PgExecutor<'_>,
    datasets: &[Uuid],
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT dataset_id, batch_id FROM datasets_batches WHERE dataset_id = ANY($1)",
        datasets,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.dataset_id, row.batch_id))
        .collect())
}

pub(crate) async fn notebook_mounts(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<MountRow>, sqlx::Error> {
    sqlx::query_as!(
        MountRow,
        r#"SELECT e.id, e.slug, e.owner_id, e.kind, (e.hidden_at IS NOT NULL) AS "hidden!",
                  v.folder, v.version,
                  EXISTS (SELECT 1 FROM datasets_syncs s
                          WHERE s.target = 'cluster' AND s.path = v.folder AND s.dataset_id = e.id
                            AND s.want = 'copy' AND s.state = 'done') AS "ready!"
           FROM datasets_in_notebooks n
           JOIN datasets_entries e ON e.id = n.dataset_id
           JOIN LATERAL (SELECT folder, version FROM datasets_versions
                         WHERE dataset_id = e.id ORDER BY version DESC LIMIT 1) v ON true
           WHERE n.owner_id = $1
           ORDER BY e.slug"#,
        owner,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn mounts_by_slug(
    executor: impl PgExecutor<'_>,
    slugs: &[String],
) -> Result<Vec<MountRow>, sqlx::Error> {
    sqlx::query_as!(
        MountRow,
        r#"SELECT e.id, e.slug, e.owner_id, e.kind, (e.hidden_at IS NOT NULL) AS "hidden!",
                  v.folder, v.version,
                  EXISTS (SELECT 1 FROM datasets_syncs s
                          WHERE s.target = 'cluster' AND s.path = v.folder AND s.dataset_id = e.id
                            AND s.want = 'copy' AND s.state = 'done') AS "ready!"
           FROM datasets_entries e
           JOIN LATERAL (SELECT folder, version FROM datasets_versions
                         WHERE dataset_id = e.id ORDER BY version DESC LIMIT 1) v ON true
           WHERE e.slug = ANY($1)
           ORDER BY e.slug"#,
        slugs,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn small_text_datasets(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    max_bytes: i64,
) -> Result<Vec<SmallRow>, sqlx::Error> {
    sqlx::query_as!(
        SmallRow,
        r#"SELECT e.id, e.name, v.version, v.bytes, v.folder, v.created_at
           FROM datasets_entries e
           JOIN LATERAL (SELECT version, bytes, folder, created_at, files, format
                         FROM datasets_versions
                         WHERE dataset_id = e.id ORDER BY version DESC LIMIT 1) v ON true
           WHERE e.owner_id = $1 AND v.files = 1 AND v.format = 'jsonl' AND v.bytes <= $2
           ORDER BY v.created_at DESC, e.id"#,
        owner,
        max_bytes,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn versions(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
) -> Result<Vec<VersionRow>, sqlx::Error> {
    sqlx::query_as!(
        VersionRow,
        "SELECT version, folder, bytes, files, format, origin, created_at
         FROM datasets_versions WHERE dataset_id = $1 ORDER BY version DESC",
        dataset,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn audit_of(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
) -> Result<Vec<AuditRow>, sqlx::Error> {
    sqlx::query_as!(
        AuditRow,
        "SELECT actor_id, action, reason, at FROM datasets_audit
         WHERE dataset_id = $1 ORDER BY at DESC, id DESC",
        dataset,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn insert_entry(
    executor: impl PgExecutor<'_>,
    entry: &NewEntry<'_>,
) -> Result<bool, sqlx::Error> {
    let inserted = sqlx::query!(
        "INSERT INTO datasets_entries (id, slug, owner_id, kind, name, description, source, licence,
                                       personal_data, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)
         ON CONFLICT (slug) DO NOTHING",
        entry.id,
        entry.slug,
        entry.owner,
        entry.kind,
        entry.name,
        entry.description,
        entry.source,
        entry.licence,
        entry.personal_data,
        entry.at,
    )
    .execute(executor)
    .await?;
    Ok(inserted.rows_affected() == 1)
}

pub(crate) async fn update_entry(
    executor: impl PgExecutor<'_>,
    change: &EntryChange<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE datasets_entries
         SET kind = $2, name = $3, description = $4, source = $5, licence = $6,
             personal_data = $7, updated_at = $8
         WHERE id = $1",
        change.id,
        change.kind,
        change.name,
        change.description,
        change.source,
        change.licence,
        change.personal_data,
        change.at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn lock_entry(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT owner_id FROM datasets_entries WHERE id = $1 FOR UPDATE",
        dataset,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn next_version(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT COALESCE(MAX(version), 0) + 1 AS "next!" FROM datasets_versions
           WHERE dataset_id = $1"#,
        dataset,
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn insert_version(
    executor: impl PgExecutor<'_>,
    version: &NewVersion<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "WITH datasets_added AS (
             INSERT INTO datasets_versions (dataset_id, version, folder, bytes, files, format,
                                            origin, added_by, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             RETURNING dataset_id
         )
         UPDATE datasets_entries SET updated_at = $9 WHERE id IN (SELECT dataset_id FROM datasets_added)",
        version.dataset,
        version.version,
        version.folder,
        version.bytes,
        version.files,
        version.format,
        version.origin,
        version.by,
        version.at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn set_batches(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
    batches: &[Uuid],
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "WITH cleared AS (DELETE FROM datasets_batches WHERE dataset_id = $1)
         INSERT INTO datasets_batches (dataset_id, batch_id)
         SELECT $1, batch FROM UNNEST($2::uuid[]) AS chosen (batch)
         ON CONFLICT DO NOTHING",
        dataset,
        batches,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn clear_batches(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM datasets_batches WHERE dataset_id = $1",
        dataset
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn delete_entry(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM datasets_entries WHERE id = $1", dataset)
        .execute(executor)
        .await
        .map(drop)
}

pub(crate) async fn set_hidden(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
    by: Uuid,
    reason: Option<&str>,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE datasets_entries
         SET hidden_at = CASE WHEN $3::text IS NULL THEN NULL ELSE $4::timestamptz END,
             hidden_by = CASE WHEN $3::text IS NULL THEN NULL ELSE $2::uuid END,
             hidden_reason = $3, updated_at = $4
         WHERE id = $1",
        dataset,
        by,
        reason,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn insert_audit(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
    actor: Uuid,
    action: &str,
    reason: &str,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO datasets_audit (id, dataset_id, actor_id, action, reason, at)
         VALUES ($1, $2, $3, $4, $5, $6)",
        Uuid::now_v7(),
        dataset,
        actor,
        action,
        reason,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn add_to_notebook(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    dataset: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO datasets_in_notebooks (owner_id, dataset_id, added_at) VALUES ($1, $2, $3)
         ON CONFLICT DO NOTHING",
        owner,
        dataset,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn remove_from_notebook(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    dataset: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM datasets_in_notebooks WHERE owner_id = $1 AND dataset_id = $2",
        owner,
        dataset,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn slug_taken(
    executor: impl PgExecutor<'_>,
    slug: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM datasets_entries WHERE slug = $1)")
        .bind(slug)
        .fetch_one(executor)
        .await
}

pub(crate) async fn insert_upload(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    owner: Uuid,
    origin: &str,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO datasets_uploads (id, owner_id, bytes, files, origin, created_at)
         VALUES ($1, $2, 0, 0, $3, $4)",
        id,
        owner,
        origin,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn upload(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<UploadRow>, sqlx::Error> {
    sqlx::query_as!(
        UploadRow,
        "SELECT owner_id, origin FROM datasets_uploads WHERE id = $1",
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn grow_upload(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    bytes: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE datasets_uploads SET bytes = bytes + $2, files = files + 1 WHERE id = $1",
        id,
        bytes,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn delete_upload(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM datasets_uploads WHERE id = $1", id)
        .execute(executor)
        .await
        .map(drop)
}

pub(crate) async fn take_stale_uploads(
    executor: impl PgExecutor<'_>,
    before: OffsetDateTime,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "DELETE FROM datasets_uploads WHERE created_at < $1 RETURNING id",
        before,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn used_bytes(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT (COALESCE((SELECT SUM(v.bytes) FROM datasets_versions v
                            JOIN datasets_entries e ON e.id = v.dataset_id
                            WHERE e.owner_id = $1), 0)
                 + COALESCE((SELECT SUM(bytes) FROM datasets_uploads WHERE owner_id = $1), 0)
                )::bigint AS "used!""#,
        owner,
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn extra_gib(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT COALESCE(SUM(granted_gib), 0)::bigint AS "extra!" FROM datasets_storage_requests
           WHERE owner_id = $1 AND status = 'approved'"#,
        owner,
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn remember_person(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    base_gib: i32,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO datasets_people (owner_id, base_gib, seen_at) VALUES ($1, $2, $3)
         ON CONFLICT (owner_id) DO UPDATE SET base_gib = EXCLUDED.base_gib, seen_at = EXCLUDED.seen_at",
        owner,
        base_gib,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn base_gib(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Option<i32>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT base_gib FROM datasets_people WHERE owner_id = $1",
        owner,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn people_usage(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<PersonUsage>, sqlx::Error> {
    sqlx::query_as!(
        PersonUsage,
        r#"SELECT p.owner_id, p.base_gib,
                  (COALESCE((SELECT SUM(v.bytes) FROM datasets_versions v
                             JOIN datasets_entries e ON e.id = v.dataset_id
                             WHERE e.owner_id = p.owner_id), 0)
                   + COALESCE((SELECT SUM(u.bytes) FROM datasets_uploads u
                               WHERE u.owner_id = p.owner_id), 0))::bigint AS "used!",
                  (SELECT COUNT(*) FROM datasets_entries e WHERE e.owner_id = p.owner_id) AS "datasets!",
                  COALESCE((SELECT SUM(r.granted_gib) FROM datasets_storage_requests r
                            WHERE r.owner_id = p.owner_id AND r.status = 'approved'), 0)::bigint
                      AS "extra_gib!"
           FROM datasets_people p
           ORDER BY 3 DESC, p.owner_id"#,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn insert_request(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    gib: i32,
    reason: &str,
    at: OffsetDateTime,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO datasets_storage_requests (id, owner_id, requested_gib, reason, status,
                                                created_at, updated_at)
         VALUES ($1, $2, $3, $4, 'pending', $5, $5)",
        id,
        owner,
        gib,
        reason,
        at,
    )
    .execute(executor)
    .await?;
    Ok(id)
}

pub(crate) fn is_second_open_request(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.constraint())
        == Some(ONE_OPEN_REQUEST)
}

pub(crate) async fn requests_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as!(
        RequestRow,
        "SELECT id, owner_id, requested_gib, reason, status, granted_gib, decision_note,
                created_at, decided_at
         FROM datasets_storage_requests WHERE owner_id = $1
         ORDER BY created_at DESC, id DESC LIMIT 5",
        owner,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn open_and_recent_requests(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as!(
        RequestRow,
        "SELECT id, owner_id, requested_gib, reason, status, granted_gib, decision_note,
                created_at, decided_at
         FROM datasets_storage_requests
         ORDER BY status <> 'pending', created_at DESC, id DESC
         LIMIT 100",
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn decide_request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    approve: bool,
    granted_gib: Option<i32>,
    by: Uuid,
    note: Option<&str>,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let decided = sqlx::query!(
        "UPDATE datasets_storage_requests
         SET status = CASE WHEN $2 THEN 'approved' ELSE 'declined' END,
             granted_gib = CASE WHEN $2 THEN COALESCE($3, requested_gib) END,
             decided_by = $4, decision_note = $5, decided_at = $6, updated_at = $6
         WHERE id = $1 AND status = 'pending'",
        id,
        approve,
        granted_gib,
        by,
        note,
        at,
    )
    .execute(executor)
    .await?;
    Ok(decided.rows_affected() == 1)
}

pub(crate) async fn decided_request(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<(Uuid, Option<i32>)>, sqlx::Error> {
    sqlx::query_as("SELECT owner_id, granted_gib FROM datasets_storage_requests WHERE id = $1")
        .bind(id)
        .fetch_optional(executor)
        .await
}

pub(crate) async fn insert_pending(
    executor: impl PgExecutor<'_>,
    state: &str,
    owner: Uuid,
    verifier: &str,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO datasets_onedrive_pending (state, owner_id, verifier, created_at)
         VALUES ($1, $2, $3, $4)",
        state,
        owner,
        verifier,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn take_pending(
    executor: impl PgExecutor<'_>,
    state: &str,
) -> Result<Option<PendingRow>, sqlx::Error> {
    sqlx::query_as!(
        PendingRow,
        "DELETE FROM datasets_onedrive_pending WHERE state = $1
         RETURNING owner_id, verifier, created_at",
        state,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn forget_pending_before(
    executor: impl PgExecutor<'_>,
    before: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM datasets_onedrive_pending WHERE created_at < $1",
        before,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn save_link(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
    drive_owner: &str,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO datasets_onedrive_links (owner_id, drive_owner, connected_at)
         VALUES ($1, $2, $3)
         ON CONFLICT (owner_id) DO UPDATE
         SET drive_owner = EXCLUDED.drive_owner, connected_at = EXCLUDED.connected_at",
        owner,
        drive_owner,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn link(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Option<LinkRow>, sqlx::Error> {
    sqlx::query_as!(
        LinkRow,
        "SELECT drive_owner, connected_at FROM datasets_onedrive_links WHERE owner_id = $1",
        owner,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn delete_link(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM datasets_onedrive_links WHERE owner_id = $1",
        owner,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn insert_import(
    executor: impl PgExecutor<'_>,
    import: &ImportRow,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO datasets_onedrive_imports (id, owner_id, item_id, item_name, dataset_id,
                                                status, message, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)",
        import.id,
        import.owner_id,
        import.item_id,
        import.item_name,
        import.dataset_id,
        import.status,
        import.message,
        import.created_at,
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
        "SELECT id, owner_id, item_id, item_name, dataset_id, status, message, created_at
         FROM datasets_onedrive_imports WHERE id = $1",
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
        "SELECT id, owner_id, item_id, item_name, dataset_id, status, message, created_at
         FROM datasets_onedrive_imports WHERE owner_id = $1
         ORDER BY created_at DESC, id DESC LIMIT 10",
        owner,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn set_import(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    status: &str,
    message: Option<&str>,
    dataset: Option<Uuid>,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE datasets_onedrive_imports
         SET status = $2, message = $3, dataset_id = COALESCE($4, dataset_id), updated_at = $5
         WHERE id = $1",
        id,
        status,
        message,
        dataset,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) struct SyncRow {
    pub(crate) target: String,
    pub(crate) path: String,
    pub(crate) dataset_id: Uuid,
    pub(crate) version: i32,
    pub(crate) folder: String,
    pub(crate) bytes: i64,
    pub(crate) files: i32,
    pub(crate) want: String,
    pub(crate) state: String,
    pub(crate) running: Option<String>,
    pub(crate) workload: Option<String>,
    pub(crate) token_hash: Option<String>,
    pub(crate) attempts: i32,
    pub(crate) error: Option<String>,
    pub(crate) next_at: OffsetDateTime,
    pub(crate) started_at: Option<OffsetDateTime>,
    pub(crate) updated_at: OffsetDateTime,
}

pub(crate) struct SyncFacts {
    pub(crate) kind: String,
    pub(crate) slug: String,
    pub(crate) hidden: bool,
    pub(crate) marked: bool,
}

pub(crate) async fn sync_facts(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
) -> Result<Option<SyncFacts>, sqlx::Error> {
    sqlx::query_as!(
        SyncFacts,
        r#"SELECT e.kind, e.slug, (e.hidden_at IS NOT NULL) AS "hidden!",
                  EXISTS (SELECT 1 FROM datasets_in_aidaptiv a WHERE a.dataset_id = e.id) AS "marked!"
           FROM datasets_entries e WHERE e.id = $1
           FOR UPDATE"#,
        dataset,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn syncs_for_update(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
    targets: &[String],
    paths: &[String],
) -> Result<Vec<SyncRow>, sqlx::Error> {
    sqlx::query_as!(
        SyncRow,
        r#"SELECT target, path, dataset_id, version, folder, bytes, files, want, state, running,
                  workload, token_hash, attempts, error, next_at, started_at, updated_at
           FROM datasets_syncs
           WHERE dataset_id = $1
              OR (target, path) IN (SELECT * FROM UNNEST($2::text[], $3::text[]))
           ORDER BY target, path
           FOR UPDATE"#,
        dataset,
        targets,
        paths,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn syncs_of(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
) -> Result<Vec<SyncRow>, sqlx::Error> {
    sqlx::query_as!(
        SyncRow,
        r#"SELECT target, path, dataset_id, version, folder, bytes, files, want, state, running,
                  workload, token_hash, attempts, error, next_at, started_at, updated_at
           FROM datasets_syncs WHERE dataset_id = $1
           ORDER BY target, version DESC"#,
        dataset,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn save_sync(
    executor: impl PgExecutor<'_>,
    row: &SyncRow,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO datasets_syncs (target, path, dataset_id, version, folder, bytes, files, want,
                                     state, running, workload, token_hash, attempts, error,
                                     next_at, started_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
         ON CONFLICT (target, path) DO UPDATE
         SET dataset_id = $3, version = $4, folder = $5, bytes = $6, files = $7, want = $8,
             state = $9, running = $10, workload = $11, token_hash = $12, attempts = $13,
             error = $14, next_at = $15, started_at = $16, updated_at = $17",
        row.target,
        row.path,
        row.dataset_id,
        row.version,
        row.folder,
        row.bytes,
        row.files,
        row.want,
        row.state,
        row.running,
        row.workload,
        row.token_hash,
        row.attempts,
        row.error,
        row.next_at,
        row.started_at,
        row.updated_at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn forget_sync(
    executor: impl PgExecutor<'_>,
    target: &str,
    path: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM datasets_syncs WHERE target = $1 AND path = $2",
        target,
        path,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn running_syncs(
    executor: impl PgExecutor<'_>,
    targets: &[String],
) -> Result<Vec<SyncRow>, sqlx::Error> {
    sqlx::query_as!(
        SyncRow,
        r#"SELECT target, path, dataset_id, version, folder, bytes, files, want, state, running,
                  workload, token_hash, attempts, error, next_at, started_at, updated_at
           FROM datasets_syncs WHERE state = 'running' AND target = ANY($1)
           ORDER BY started_at"#,
        targets,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn sync_by_workload_for_update(
    executor: impl PgExecutor<'_>,
    workload: &str,
) -> Result<Option<SyncRow>, sqlx::Error> {
    sqlx::query_as!(
        SyncRow,
        r#"SELECT target, path, dataset_id, version, folder, bytes, files, want, state, running,
                  workload, token_hash, attempts, error, next_at, started_at, updated_at
           FROM datasets_syncs WHERE workload = $1 AND state = 'running'
           FOR UPDATE"#,
        workload,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn due_syncs_for_update(
    executor: impl PgExecutor<'_>,
    targets: &[String],
    now: OffsetDateTime,
    max_attempts: i32,
    limit: i64,
) -> Result<Vec<SyncRow>, sqlx::Error> {
    sqlx::query_as!(
        SyncRow,
        r#"SELECT target, path, dataset_id, version, folder, bytes, files, want, state, running,
                  workload, token_hash, attempts, error, next_at, started_at, updated_at
           FROM datasets_syncs
           WHERE target = ANY($1) AND next_at <= $2
             AND (state = 'pending' OR (state = 'failed' AND attempts < $3))
           ORDER BY next_at, target, path
           LIMIT $4
           FOR UPDATE"#,
        targets,
        now,
        max_attempts,
        limit,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn next_sync_at(
    executor: impl PgExecutor<'_>,
    targets: &[String],
    max_attempts: i32,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT MIN(CASE WHEN state = 'running' THEN updated_at ELSE next_at END) AS "next?"
           FROM datasets_syncs
           WHERE target = ANY($1)
             AND (state IN ('pending', 'running')
                  OR (state = 'failed' AND attempts < $2))"#,
        targets,
        max_attempts,
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn copying_sync_by_token(
    executor: impl PgExecutor<'_>,
    token_hash: &str,
) -> Result<Option<SyncRow>, sqlx::Error> {
    sqlx::query_as!(
        SyncRow,
        r#"SELECT target, path, dataset_id, version, folder, bytes, files, want, state, running,
                  workload, token_hash, attempts, error, next_at, started_at, updated_at
           FROM datasets_syncs
           WHERE token_hash = $1 AND state = 'running' AND running = 'copy'"#,
        token_hash,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn sync_token_owner(
    executor: impl PgExecutor<'_>,
    token_hash: &str,
    started_after: OffsetDateTime,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT e.owner_id FROM datasets_syncs s
         JOIN datasets_entries e ON e.id = s.dataset_id
         WHERE s.token_hash = $1 AND s.state = 'running' AND s.running = 'copy'
           AND s.started_at > $2",
        token_hash,
        started_after,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn retry_syncs(
    executor: impl PgExecutor<'_>,
    dataset: Uuid,
    now: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        "UPDATE datasets_syncs SET state = 'pending', attempts = 0, next_at = $2, updated_at = $2
         WHERE dataset_id = $1 AND state = 'failed'",
        dataset,
        now,
    )
    .execute(executor)
    .await
    .map(|done| done.rows_affected())
}

pub(crate) async fn datasets_to_reconcile(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT id AS "id!" FROM datasets_entries
           UNION
           SELECT dataset_id FROM datasets_syncs"#,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn mark_for_aidaptiv(
    executor: impl PgExecutor<'_>,
    person: Uuid,
    dataset: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO datasets_in_aidaptiv (person_id, dataset_id, added_at) VALUES ($1, $2, $3)
         ON CONFLICT DO NOTHING",
        person,
        dataset,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn unmark_for_aidaptiv(
    executor: impl PgExecutor<'_>,
    person: Uuid,
    dataset: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM datasets_in_aidaptiv WHERE person_id = $1 AND dataset_id = $2",
        person,
        dataset,
    )
    .execute(executor)
    .await
    .map(drop)
}
