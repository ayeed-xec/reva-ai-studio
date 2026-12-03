use sqlx::{PgConnection, PgExecutor};
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::capacity::{Capacity, ClassSlot, Reservation, TimeSlot};
use crate::domain::{
    AssignmentId, ClassName, ClassSlotId, CohortId, Lab, LabId, LabSlug, LabTitle, Manifest, Rung,
    RuntimeKind, Summary, Version, VersionNumber,
};
use crate::error::LabError;

pub(crate) struct LabListing {
    pub id: LabId,
    pub slug: String,
    pub title: String,
    pub latest_version: i32,
    pub latest_published_at: Option<OffsetDateTime>,
    pub published_assignments: Vec<Uuid>,
    pub published_batches: Vec<Uuid>,
}

pub(crate) struct AssignmentRow {
    pub id: AssignmentId,
    pub version: i32,
    pub cohort_id: CohortId,
    pub capacity: Capacity,
    pub opens_at: OffsetDateTime,
    pub due_at: OffsetDateTime,
    pub class_slot_id: Option<ClassSlotId>,
    pub class_name: Option<String>,
    pub starts_at: Option<OffsetDateTime>,
    pub ends_at: Option<OffsetDateTime>,
}

pub(crate) struct OpenLabRow {
    pub id: AssignmentId,
    pub lab_id: LabId,
    pub slug: String,
    pub title: String,
    pub summary: String,
    pub version: i32,
    pub cohort_id: CohortId,
    pub rung: Rung,
    pub runtime: RuntimeKind,
    pub memory_mb: Option<i32>,
    pub input_tokens: i32,
    pub output_tokens: i32,
    pub opens_at: OffsetDateTime,
    pub due_at: OffsetDateTime,
    pub class_slot_id: Option<ClassSlotId>,
    pub class_name: Option<String>,
    pub starts_at: Option<OffsetDateTime>,
    pub ends_at: Option<OffsetDateTime>,
}

pub struct LibrarySourceRow {
    pub library_id: String,
    pub library_version: i32,
    pub title: String,
    pub latest_version: i32,
}

pub(crate) struct NewAssignment {
    pub id: AssignmentId,
    pub lab: LabId,
    pub version: VersionNumber,
    pub cohort: CohortId,
    pub class_slot: Option<ClassSlotId>,
    pub capacity: Capacity,
    pub opens_at: OffsetDateTime,
    pub due_at: OffsetDateTime,
    pub published_by: UserId,
}

struct LabRow {
    id: LabId,
    slug: String,
    title: String,
    summary: String,
}

struct VersionRow {
    number: i32,
    rung: Rung,
    runtime: RuntimeKind,
    memory_mb: Option<i32>,
    input_tokens: i32,
    output_tokens: i32,
    published_at: Option<OffsetDateTime>,
}

struct ClassSlotRow {
    id: ClassSlotId,
    cohort_id: CohortId,
    name: String,
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
}

struct ReservationRow {
    class_slot_id: ClassSlotId,
    class_name: String,
    lab_title: String,
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
}

pub(crate) fn stored_number(value: u32, column: &'static str) -> Result<i32, LabError> {
    i32::try_from(value).map_err(|_| LabError::StoredValue(column))
}

pub(crate) fn read_number(value: i32, column: &'static str) -> Result<u32, LabError> {
    u32::try_from(value).map_err(|_| LabError::StoredValue(column))
}

pub(crate) fn read_version_number(value: i32) -> Result<VersionNumber, LabError> {
    VersionNumber::new(read_number(value, "version")?).ok_or(LabError::StoredValue("version"))
}

pub(crate) fn read_manifest(
    rung: Rung,
    runtime: RuntimeKind,
    memory_mb: Option<i32>,
    input_tokens: i32,
    output_tokens: i32,
) -> Result<Manifest, LabError> {
    Manifest::new(
        rung,
        runtime,
        memory_mb
            .map(|memory| read_number(memory, "memory_mb"))
            .transpose()?,
        read_number(input_tokens, "input_tokens")?,
        read_number(output_tokens, "output_tokens")?,
    )
    .map_err(|_| LabError::StoredValue("manifest"))
}

pub(crate) fn read_period(
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
) -> Result<TimeSlot, LabError> {
    TimeSlot::new(starts_at, ends_at).map_err(|_| LabError::StoredValue("ends_at"))
}

impl TryFrom<LabRow> for Lab {
    type Error = LabError;

    fn try_from(row: LabRow) -> Result<Self, LabError> {
        Ok(Self {
            id: row.id,
            slug: LabSlug::parse(&row.slug).map_err(|_| LabError::StoredValue("slug"))?,
            title: LabTitle::parse(&row.title).map_err(|_| LabError::StoredValue("title"))?,
            summary: Summary::parse(&row.summary).map_err(|_| LabError::StoredValue("summary"))?,
        })
    }
}

impl TryFrom<VersionRow> for Version {
    type Error = LabError;

    fn try_from(row: VersionRow) -> Result<Self, LabError> {
        Ok(Self {
            number: read_version_number(row.number)?,
            manifest: read_manifest(
                row.rung,
                row.runtime,
                row.memory_mb,
                row.input_tokens,
                row.output_tokens,
            )?,
            published_at: row.published_at,
        })
    }
}

impl TryFrom<ClassSlotRow> for ClassSlot {
    type Error = LabError;

    fn try_from(row: ClassSlotRow) -> Result<Self, LabError> {
        Ok(Self {
            id: row.id,
            cohort: row.cohort_id,
            name: ClassName::parse(&row.name).map_err(|_| LabError::StoredValue("name"))?,
            period: read_period(row.starts_at, row.ends_at)?,
        })
    }
}

impl TryFrom<ReservationRow> for Reservation {
    type Error = LabError;

    fn try_from(row: ReservationRow) -> Result<Self, LabError> {
        Ok(Self {
            class_slot: row.class_slot_id,
            class_name: ClassName::parse(&row.class_name)
                .map_err(|_| LabError::StoredValue("name"))?,
            lab_title: LabTitle::parse(&row.lab_title)
                .map_err(|_| LabError::StoredValue("title"))?,
            period: read_period(row.starts_at, row.ends_at)?,
        })
    }
}

pub(crate) async fn insert_lab(
    executor: impl PgExecutor<'_>,
    lab: &Lab,
    created_by: UserId,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO labs_labs (id, slug, title, summary, created_by) VALUES ($1, $2, $3, $4, $5)",
        lab.id.as_uuid(),
        lab.slug.as_str(),
        lab.title.as_str(),
        lab.summary.as_str(),
        created_by.as_uuid(),
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn set_library_source(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    library_id: &str,
    library_version: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE labs_labs SET library_id = $2, library_version = $3 WHERE id = $1",
        lab.as_uuid(),
        library_id,
        library_version,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn library_source(
    executor: impl PgExecutor<'_>,
    lab: LabId,
) -> Result<Option<LibrarySourceRow>, sqlx::Error> {
    sqlx::query_as!(
        LibrarySourceRow,
        r#"SELECT l.library_id AS "library_id!", l.library_version AS "library_version!", v.title,
                  (SELECT max(newer.version) FROM labs_library_versions newer
                   WHERE newer.library_id = l.library_id AND newer.status = 'ready') AS "latest_version!"
           FROM labs_labs l
           JOIN labs_library_versions v
               ON v.library_id = l.library_id AND v.version = l.library_version
           WHERE l.id = $1"#,
        lab.as_uuid(),
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn insert_version(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    number: VersionNumber,
    manifest: &Manifest,
) -> Result<(), LabError> {
    sqlx::query!(
        "INSERT INTO labs_versions (lab_id, number, rung, runtime, memory_mb, input_tokens, output_tokens)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        lab.as_uuid(),
        stored_number(number.get(), "number")?,
        manifest.rung as Rung,
        manifest.runtime.kind() as RuntimeKind,
        manifest
            .runtime
            .memory_mb()
            .map(|memory| stored_number(memory, "memory_mb"))
            .transpose()?,
        stored_number(manifest.input_tokens.get(), "input_tokens")?,
        stored_number(manifest.output_tokens.get(), "output_tokens")?,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn update_manifest(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    number: VersionNumber,
    manifest: &Manifest,
) -> Result<(), LabError> {
    sqlx::query!(
        "UPDATE labs_versions
         SET rung = $3, runtime = $4, memory_mb = $5, input_tokens = $6, output_tokens = $7, updated_at = now()
         WHERE lab_id = $1 AND number = $2",
        lab.as_uuid(),
        stored_number(number.get(), "number")?,
        manifest.rung as Rung,
        manifest.runtime.kind() as RuntimeKind,
        manifest
            .runtime
            .memory_mb()
            .map(|memory| stored_number(memory, "memory_mb"))
            .transpose()?,
        stored_number(manifest.input_tokens.get(), "input_tokens")?,
        stored_number(manifest.output_tokens.get(), "output_tokens")?,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn mark_published(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    number: VersionNumber,
    now: OffsetDateTime,
) -> Result<(), LabError> {
    sqlx::query!(
        "UPDATE labs_versions SET published_at = $3, updated_at = $3
         WHERE lab_id = $1 AND number = $2 AND published_at IS NULL",
        lab.as_uuid(),
        stored_number(number.get(), "number")?,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn labs_among(
    executor: impl PgExecutor<'_>,
    only: Option<&[Uuid]>,
) -> Result<Vec<LabListing>, sqlx::Error> {
    sqlx::query_as!(
        LabListing,
        r#"SELECT l.id AS "id: LabId", l.slug, l.title,
                  v.number AS latest_version, v.published_at AS latest_published_at,
                  coalesce((SELECT array_agg(a.id ORDER BY a.opens_at, a.id) FROM labs_assignments a
                            WHERE a.lab_id = l.id), '{}') AS "published_assignments!",
                  coalesce((SELECT array_agg(a.cohort_id ORDER BY a.opens_at, a.id) FROM labs_assignments a
                            WHERE a.lab_id = l.id), '{}') AS "published_batches!"
           FROM labs_labs l
           JOIN labs_versions v ON v.lab_id = l.id
               AND v.number = (SELECT max(number) FROM labs_versions latest WHERE latest.lab_id = l.id)
           WHERE $1::uuid[] IS NULL OR l.id = ANY($1)
           ORDER BY l.created_at DESC"#,
        only,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn find_lab(
    executor: impl PgExecutor<'_>,
    lab: LabId,
) -> Result<Option<Lab>, LabError> {
    sqlx::query_as!(
        LabRow,
        r#"SELECT id AS "id: LabId", slug, title, summary FROM labs_labs WHERE id = $1"#,
        lab.as_uuid(),
    )
    .fetch_optional(executor)
    .await?
    .map(Lab::try_from)
    .transpose()
}

pub(crate) async fn lock_lab(
    connection: &mut PgConnection,
    lab: LabId,
) -> Result<Option<Lab>, LabError> {
    sqlx::query_as!(
        LabRow,
        r#"SELECT id AS "id: LabId", slug, title, summary FROM labs_labs WHERE id = $1 FOR UPDATE"#,
        lab.as_uuid(),
    )
    .fetch_optional(connection)
    .await?
    .map(Lab::try_from)
    .transpose()
}

pub(crate) async fn is_published(
    executor: impl PgExecutor<'_>,
    lab: LabId,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM labs_assignments WHERE lab_id = $1) AS "published!""#,
        lab.as_uuid(),
    )
    .fetch_one(executor)
    .await
}

pub(crate) async fn labs_coded(
    executor: impl PgExecutor<'_>,
    code: &str,
    batches: &[Uuid],
    now: OffsetDateTime,
) -> Result<Vec<(Uuid, bool)>, sqlx::Error> {
    Ok(sqlx::query!(
        r#"SELECT l.id,
                  EXISTS (SELECT 1 FROM labs_assignments a
                          WHERE a.lab_id = l.id AND a.opens_at <= $3 AND a.cohort_id = ANY($2)) AS "open!"
           FROM labs_labs l
           WHERE lower(l.slug) = lower($1)
           ORDER BY l.created_at"#,
        code,
        batches,
        now,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(|row| (row.id, row.open))
    .collect())
}

pub(crate) async fn versions(
    executor: impl PgExecutor<'_>,
    lab: LabId,
) -> Result<Vec<Version>, LabError> {
    sqlx::query_as!(
        VersionRow,
        r#"SELECT number, rung AS "rung: Rung", runtime AS "runtime: RuntimeKind", memory_mb,
                  input_tokens, output_tokens, published_at
           FROM labs_versions WHERE lab_id = $1 ORDER BY number DESC"#,
        lab.as_uuid(),
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(Version::try_from)
    .collect()
}

pub(crate) async fn lock_version(
    connection: &mut PgConnection,
    lab: LabId,
    number: VersionNumber,
) -> Result<Option<Version>, LabError> {
    sqlx::query_as!(
        VersionRow,
        r#"SELECT number, rung AS "rung: Rung", runtime AS "runtime: RuntimeKind", memory_mb,
                  input_tokens, output_tokens, published_at
           FROM labs_versions WHERE lab_id = $1 AND number = $2 FOR UPDATE"#,
        lab.as_uuid(),
        stored_number(number.get(), "number")?,
    )
    .fetch_optional(connection)
    .await?
    .map(Version::try_from)
    .transpose()
}

pub(crate) async fn lock_latest_version(
    connection: &mut PgConnection,
    lab: LabId,
) -> Result<Option<Version>, LabError> {
    sqlx::query_as!(
        VersionRow,
        r#"SELECT number, rung AS "rung: Rung", runtime AS "runtime: RuntimeKind", memory_mb,
                  input_tokens, output_tokens, published_at
           FROM labs_versions WHERE lab_id = $1 ORDER BY number DESC LIMIT 1 FOR UPDATE"#,
        lab.as_uuid(),
    )
    .fetch_optional(connection)
    .await?
    .map(Version::try_from)
    .transpose()
}

pub(crate) async fn insert_class_slot(
    executor: impl PgExecutor<'_>,
    slot: &ClassSlot,
    created_by: UserId,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO labs_class_slots (id, cohort_id, name, starts_at, ends_at, created_by)
         VALUES ($1, $2, $3, $4, $5, $6)",
        slot.id.as_uuid(),
        slot.cohort.as_uuid(),
        slot.name.as_str(),
        slot.period.starts_at(),
        slot.period.ends_at(),
        created_by.as_uuid(),
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn class_slots_ending_after(
    executor: impl PgExecutor<'_>,
    now: OffsetDateTime,
) -> Result<Vec<ClassSlot>, LabError> {
    sqlx::query_as!(
        ClassSlotRow,
        r#"SELECT id AS "id: ClassSlotId", cohort_id AS "cohort_id: CohortId", name, starts_at, ends_at
           FROM labs_class_slots WHERE ends_at > $1 ORDER BY starts_at, name"#,
        now,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(ClassSlot::try_from)
    .collect()
}

pub(crate) async fn find_class_slot(
    executor: impl PgExecutor<'_>,
    id: ClassSlotId,
) -> Result<Option<ClassSlot>, LabError> {
    sqlx::query_as!(
        ClassSlotRow,
        r#"SELECT id AS "id: ClassSlotId", cohort_id AS "cohort_id: CohortId", name, starts_at, ends_at
           FROM labs_class_slots WHERE id = $1"#,
        id.as_uuid(),
    )
    .fetch_optional(executor)
    .await?
    .map(ClassSlot::try_from)
    .transpose()
}

pub(crate) async fn serialize_publishing(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query!("LOCK TABLE labs_assignments IN SHARE ROW EXCLUSIVE MODE")
        .execute(connection)
        .await
        .map(drop)
}

pub(crate) async fn reservations_overlapping(
    executor: impl PgExecutor<'_>,
    period: TimeSlot,
) -> Result<Vec<Reservation>, LabError> {
    sqlx::query_as!(
        ReservationRow,
        r#"SELECT s.id AS "class_slot_id: ClassSlotId", s.name AS class_name, l.title AS lab_title,
                  s.starts_at, s.ends_at
           FROM labs_assignments a
           JOIN labs_class_slots s ON s.id = a.class_slot_id
           JOIN labs_labs l ON l.id = a.lab_id
           WHERE a.capacity = 'reserved' AND s.starts_at < $2 AND $1 < s.ends_at
           ORDER BY s.starts_at, s.name"#,
        period.starts_at(),
        period.ends_at(),
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(Reservation::try_from)
    .collect()
}

pub(crate) async fn insert_assignment(
    executor: impl PgExecutor<'_>,
    assignment: &NewAssignment,
) -> Result<(), LabError> {
    sqlx::query!(
        "INSERT INTO labs_assignments
             (id, lab_id, version, cohort_id, class_slot_id, capacity, opens_at, due_at, published_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        assignment.id.as_uuid(),
        assignment.lab.as_uuid(),
        stored_number(assignment.version.get(), "version")?,
        assignment.cohort.as_uuid(),
        assignment.class_slot.map(ClassSlotId::as_uuid),
        assignment.capacity as Capacity,
        assignment.opens_at,
        assignment.due_at,
        assignment.published_by.as_uuid(),
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn assignments_of_lab(
    executor: impl PgExecutor<'_>,
    lab: LabId,
) -> Result<Vec<AssignmentRow>, sqlx::Error> {
    sqlx::query_as!(
        AssignmentRow,
        r#"SELECT a.id AS "id: AssignmentId", a.version, a.cohort_id AS "cohort_id: CohortId",
                  a.capacity AS "capacity: Capacity", a.opens_at, a.due_at,
                  s.id AS "class_slot_id?: ClassSlotId", s.name AS "class_name?",
                  s.starts_at AS "starts_at?", s.ends_at AS "ends_at?"
           FROM labs_assignments a
           LEFT JOIN labs_class_slots s ON s.id = a.class_slot_id
           WHERE a.lab_id = $1
           ORDER BY a.opens_at DESC"#,
        lab.as_uuid(),
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn open_assignments(
    executor: impl PgExecutor<'_>,
    now: OffsetDateTime,
    batches: &[Uuid],
    only: Option<AssignmentId>,
) -> Result<Vec<OpenLabRow>, sqlx::Error> {
    sqlx::query_as!(
        OpenLabRow,
        r#"SELECT a.id AS "id: AssignmentId", l.id AS "lab_id: LabId", l.slug, l.title, l.summary,
                  a.version, a.cohort_id AS "cohort_id: CohortId", v.rung AS "rung: Rung", v.runtime AS "runtime: RuntimeKind",
                  v.memory_mb, v.input_tokens, v.output_tokens, a.opens_at, a.due_at,
                  s.id AS "class_slot_id?: ClassSlotId", s.name AS "class_name?",
                  s.starts_at AS "starts_at?", s.ends_at AS "ends_at?"
           FROM labs_assignments a
           JOIN labs_labs l ON l.id = a.lab_id
           JOIN labs_versions v ON v.lab_id = a.lab_id AND v.number = a.version
           LEFT JOIN labs_class_slots s ON s.id = a.class_slot_id
           WHERE a.opens_at <= $1 AND ($2::uuid IS NULL OR a.id = $2) AND a.cohort_id = ANY($3)
           ORDER BY a.due_at, l.title"#,
        now,
        only.map(AssignmentId::as_uuid),
        batches,
    )
    .fetch_all(executor)
    .await
}
