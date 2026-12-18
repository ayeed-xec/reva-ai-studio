use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) async fn prompt(pool: &PgPool, name: &str) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT body FROM chat_prompts WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
}

pub(crate) async fn strictness(
    pool: &PgPool,
    batches: &[Uuid],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT strictness FROM chat_batch_tutoring WHERE batch_id = ANY($1)")
        .bind(batches)
        .fetch_all(pool)
        .await
}

pub(crate) async fn set_strictness(
    pool: &PgPool,
    batch: Uuid,
    strictness: &str,
    by: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO chat_batch_tutoring (batch_id, strictness, set_by, set_at) \
         VALUES ($1, $2, $3, $4) ON CONFLICT (batch_id) DO UPDATE \
         SET strictness = EXCLUDED.strictness, set_by = EXCLUDED.set_by, set_at = EXCLUDED.set_at",
    )
    .bind(batch)
    .bind(strictness)
    .bind(by)
    .bind(at)
    .execute(pool)
    .await
    .map(|_| ())
}

pub(crate) struct NewAttachment<'a> {
    pub(crate) id: Uuid,
    pub(crate) user: Uuid,
    pub(crate) name: &'a str,
    pub(crate) kind: &'a str,
    pub(crate) size: i64,
    pub(crate) blob_key: &'a str,
    pub(crate) at: OffsetDateTime,
}

#[derive(sqlx::FromRow)]
pub(crate) struct AttachmentRow {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) blob_key: String,
}

pub(crate) async fn add_attachment(
    pool: &PgPool,
    attachment: NewAttachment<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO chat_attachments (id, user_id, name, kind, size_bytes, blob_key, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(attachment.id)
    .bind(attachment.user)
    .bind(attachment.name)
    .bind(attachment.kind)
    .bind(attachment.size)
    .bind(attachment.blob_key)
    .bind(attachment.at)
    .execute(pool)
    .await
    .map(|_| ())
}

pub(crate) async fn attachments(
    pool: &PgPool,
    user: Uuid,
    ids: &[Uuid],
    since: OffsetDateTime,
) -> Result<Vec<AttachmentRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, kind, blob_key FROM chat_attachments \
         WHERE user_id = $1 AND id = ANY($2) AND created_at > $3",
    )
    .bind(user)
    .bind(ids)
    .bind(since)
    .fetch_all(pool)
    .await
}

pub(crate) async fn expire_attachments(
    pool: &PgPool,
    before: OffsetDateTime,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "DELETE FROM chat_attachments WHERE id IN \
         (SELECT id FROM chat_attachments WHERE created_at <= $1 ORDER BY created_at LIMIT 100) \
         RETURNING blob_key",
    )
    .bind(before)
    .fetch_all(pool)
    .await
}

#[derive(sqlx::FromRow)]
pub(crate) struct ConversationSummaryRow {
    pub(crate) id: Uuid,
    pub(crate) title: String,
    pub(crate) model: String,
    pub(crate) turns: i32,
    pub(crate) updated_at: OffsetDateTime,
}

#[derive(sqlx::FromRow)]
pub(crate) struct ConversationRow {
    pub(crate) id: Uuid,
    pub(crate) title: String,
    pub(crate) model: String,
    pub(crate) turns: serde_json::Value,
    pub(crate) summary: Option<String>,
    pub(crate) summary_turns: Option<i32>,
    pub(crate) created_at: OffsetDateTime,
    pub(crate) updated_at: OffsetDateTime,
}

pub(crate) struct SavedConversation<'a> {
    pub(crate) id: Uuid,
    pub(crate) owner: Uuid,
    pub(crate) title: &'a str,
    pub(crate) model: &'a str,
    pub(crate) turns: &'a serde_json::Value,
    pub(crate) at: OffsetDateTime,
}

pub(crate) async fn conversations(
    pool: &PgPool,
    owner: Uuid,
    limit: i64,
) -> Result<Vec<ConversationSummaryRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, title, model, jsonb_array_length(turns) AS turns, updated_at \
         FROM chat_conversations WHERE owner_id = $1 ORDER BY updated_at DESC, id DESC LIMIT $2",
    )
    .bind(owner)
    .bind(limit)
    .fetch_all(pool)
    .await
}

pub(crate) async fn conversation(
    pool: &PgPool,
    owner: Uuid,
    id: Uuid,
) -> Result<Option<ConversationRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, title, model, turns, summary, summary_turns, created_at, updated_at \
         FROM chat_conversations WHERE owner_id = $1 AND id = $2",
    )
    .bind(owner)
    .bind(id)
    .fetch_optional(pool)
    .await
}

#[derive(sqlx::FromRow)]
pub(crate) struct SummaryRow {
    pub(crate) summary: Option<String>,
    pub(crate) summary_turns: Option<i32>,
}

pub(crate) async fn summary(
    pool: &PgPool,
    owner: Uuid,
    id: Uuid,
) -> Result<Option<SummaryRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT summary, summary_turns FROM chat_conversations WHERE owner_id = $1 AND id = $2",
    )
    .bind(owner)
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub(crate) async fn save_summary(
    pool: &PgPool,
    owner: Uuid,
    id: Uuid,
    turns: i32,
    summary: &str,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE chat_conversations SET summary = $3, summary_turns = $4, summarized_at = $5 \
         WHERE id = $1 AND owner_id = $2",
    )
    .bind(id)
    .bind(owner)
    .bind(summary)
    .bind(turns)
    .bind(at)
    .execute(pool)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn insert_conversation(
    pool: &PgPool,
    saved: &SavedConversation<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO chat_conversations (id, owner_id, title, model, turns, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $6)",
    )
    .bind(saved.id)
    .bind(saved.owner)
    .bind(saved.title)
    .bind(saved.model)
    .bind(saved.turns)
    .bind(saved.at)
    .execute(pool)
    .await
    .map(|_| ())
}

pub(crate) async fn update_conversation(
    pool: &PgPool,
    saved: &SavedConversation<'_>,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE chat_conversations SET title = $3, model = $4, turns = $5, updated_at = $6 \
         WHERE id = $1 AND owner_id = $2",
    )
    .bind(saved.id)
    .bind(saved.owner)
    .bind(saved.title)
    .bind(saved.model)
    .bind(saved.turns)
    .bind(saved.at)
    .execute(pool)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn remove_conversation(
    pool: &PgPool,
    owner: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM chat_conversations WHERE id = $1 AND owner_id = $2")
        .bind(id)
        .bind(owner)
        .execute(pool)
        .await
        .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn add_notebook_answers(
    pool: &PgPool,
    student: Uuid,
    experiment: Uuid,
    pairs: &[(&str, &str)],
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    for (question, answer) in pairs {
        sqlx::query(
            "INSERT INTO chat_notebook_ai_answers (id, student_id, experiment_id, question, answer, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(Uuid::now_v7())
        .bind(student)
        .bind(experiment)
        .bind(question)
        .bind(answer)
        .bind(at)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

pub(crate) async fn save_notebook_cells(
    pool: &PgPool,
    student: Uuid,
    experiment: Uuid,
    ai_written: i32,
    total: i32,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO chat_notebook_ai_cells (student_id, experiment_id, ai_written, total, updated_at) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (student_id, experiment_id) DO UPDATE \
         SET ai_written = EXCLUDED.ai_written, total = EXCLUDED.total, updated_at = EXCLUDED.updated_at",
    )
    .bind(student)
    .bind(experiment)
    .bind(ai_written)
    .bind(total)
    .bind(at)
    .execute(pool)
    .await
    .map(|_| ())
}

#[derive(sqlx::FromRow)]
pub(crate) struct NotebookCells {
    pub(crate) experiment_id: Uuid,
    pub(crate) ai_written: i32,
    pub(crate) total: i32,
    pub(crate) suggested: i32,
    pub(crate) accepted: i32,
}

pub(crate) async fn notebook_cells(
    pool: &PgPool,
    student: Uuid,
    experiments: &[Uuid],
) -> Result<Vec<NotebookCells>, sqlx::Error> {
    sqlx::query_as(
        "SELECT experiment_id, ai_written, total, suggested, accepted FROM chat_notebook_ai_cells \
         WHERE student_id = $1 AND experiment_id = ANY($2)",
    )
    .bind(student)
    .bind(experiments)
    .fetch_all(pool)
    .await
}

#[derive(serde::Serialize, sqlx::FromRow)]
pub(crate) struct StoredAnswer {
    experiment_id: Uuid,
    question: String,
    answer: String,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

pub(crate) async fn notebook_answers(
    pool: &PgPool,
    student: Uuid,
    experiments: &[Uuid],
) -> Result<Vec<StoredAnswer>, sqlx::Error> {
    sqlx::query_as(
        "SELECT experiment_id, question, answer, created_at FROM chat_notebook_ai_answers \
         WHERE student_id = $1 AND experiment_id = ANY($2) ORDER BY created_at",
    )
    .bind(student)
    .bind(experiments)
    .fetch_all(pool)
    .await
}

pub(crate) async fn note_suggestion(
    pool: &PgPool,
    student: Uuid,
    experiment: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO chat_notebook_ai_cells (student_id, experiment_id, ai_written, total, suggested, updated_at) \
         VALUES ($1, $2, 0, 0, 1, $3) \
         ON CONFLICT (student_id, experiment_id) DO UPDATE \
         SET suggested = chat_notebook_ai_cells.suggested + 1, updated_at = EXCLUDED.updated_at",
    )
    .bind(student)
    .bind(experiment)
    .bind(at)
    .execute(pool)
    .await
    .map(|_| ())
}

pub(crate) async fn note_accept(
    pool: &PgPool,
    student: Uuid,
    experiment: Uuid,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE chat_notebook_ai_cells SET accepted = accepted + 1, updated_at = $3 \
         WHERE student_id = $1 AND experiment_id = $2 AND accepted < suggested",
    )
    .bind(student)
    .bind(experiment)
    .bind(at)
    .execute(pool)
    .await
    .map(|done| done.rows_affected() == 1)
}

pub(crate) async fn notebook_answer_count(
    pool: &PgPool,
    student: Uuid,
    experiment: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM chat_notebook_ai_answers WHERE student_id = $1 AND experiment_id = $2",
    )
    .bind(student)
    .bind(experiment)
    .fetch_one(pool)
    .await
}
