use std::collections::{BTreeSet, HashMap};

use serde::Deserialize;
use studio_auth::service as accounts;
use studio_plugin::{Caller, PluginState};
use studio_ports::blobs::{BlobError, BlobKey, BlobStore};
use studio_ports::value::InvalidValue;
use uuid::Uuid;

use crate::domain::{
    CHECKS, FileName, Invalid, Lab, LabId, LabSlug, LabTitle, Manifest, NOTEBOOK, Rung,
    RuntimeKind, SOLUTION, Summary,
};
use crate::error::LabError;
use crate::library::bundle::{self, BundleLab, Problem};
use crate::library::manifest::{LibraryManifest, Status, Track};
use crate::library::notebook::{self, Notebook};
use crate::library::store::{self, ChangeKind, NewUpload, NewVersion, UploadRow, VersionRow};
use crate::library::zip::{self, Limits};
use crate::service::{self as labs, LibraryCopy};
use crate::team::Acting;
use crate::{CREATE, MANAGE_LIBRARY, MAX_FILE_BYTES};

const LIMITS: Limits = Limits {
    entries: 5000,
    file_bytes: MAX_FILE_BYTES,
    total_bytes: 512 * 1024 * 1024,
};
const DEFAULT_INPUT_TOKENS: u32 = 512;
const DEFAULT_OUTPUT_TOKENS: u32 = 128;

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error(
        "No lab with that id and version is in the library. Open it again from the lab library."
    )]
    NotFound,
    #[error(
        "{0} is planned: it has no notebooks yet, so it cannot be used. Choose a ready lab, or ask the AI Lab administrators when it will be ready."
    )]
    Planned(String),
    #[error(
        "Only faculty can make labs from the library. Ask the AI Lab administrators for the Faculty role."
    )]
    CannotCreate,
    #[error("the bundle was not added to the library")]
    Refused(Vec<Problem>),
    #[error("the change was not saved")]
    EditRefused(Vec<Problem>),
    #[error(
        "Only faculty and administrators can change library labs. Ask the AI Lab administrators if you need to."
    )]
    CannotEdit,
    #[error(
        "Someone saved version {0} of this lab while you were editing. Open the newest version and make your change again."
    )]
    Moved(u32),
    #[error("Nothing changed, so no new version was saved.")]
    NothingChanged,
    #[error("No trial run with that id is yours. Start a new trial from the lab.")]
    TrialNotFound,
    #[error(transparent)]
    Lab(#[from] LabError),
}

impl From<sqlx::Error> for LibraryError {
    fn from(error: sqlx::Error) -> Self {
        Self::Lab(LabError::Database(error))
    }
}

impl From<BlobError> for LibraryError {
    fn from(error: BlobError) -> Self {
        Self::Lab(LabError::Files(error))
    }
}

impl From<InvalidValue> for LibraryError {
    fn from(error: InvalidValue) -> Self {
        Self::Lab(LabError::FileKey(error))
    }
}

impl From<Invalid> for LibraryError {
    fn from(error: Invalid) -> Self {
        Self::Lab(LabError::Invalid(error))
    }
}

pub struct Uploaded {
    pub id: String,
    pub version: u32,
    pub title: String,
    pub status: Status,
}

pub struct UploadReport {
    pub id: Uuid,
    pub file_name: String,
    pub added: Vec<Uploaded>,
    pub unchanged: Vec<Uploaded>,
}

#[derive(Default, Deserialize)]
pub struct Filters {
    pub course: Option<String>,
    pub year: Option<u32>,
    pub track: Option<Track>,
    pub domain: Option<String>,
    pub level: Option<String>,
    pub q: Option<String>,
}

#[derive(Default)]
pub struct Facets {
    pub courses: BTreeSet<String>,
    pub years: BTreeSet<u32>,
    pub tracks: BTreeSet<Track>,
    pub domains: BTreeSet<String>,
    pub levels: BTreeSet<String>,
}

pub struct Listing {
    pub labs: Vec<VersionRow>,
    pub facets: Facets,
}

pub struct Preview {
    pub row: VersionRow,
    pub versions: Vec<i32>,
    pub starter: Option<Notebook>,
}

pub struct Change {
    pub field: &'static str,
    pub before: String,
    pub after: String,
}

pub struct Comparison {
    pub title: String,
    pub changes: Vec<Change>,
    pub starter_changed: bool,
    pub solution_changed: bool,
    pub checks_changed: bool,
}

pub struct Choice<'a> {
    pub id: &'a str,
    pub version: u32,
    pub slug: &'a str,
    pub title: &'a str,
}

pub(crate) fn library_key(id: &str, version: i32, name: &str) -> Result<BlobKey, InvalidValue> {
    BlobKey::new(format!("library/{id}/v{version}/{name}"))
}

pub(crate) fn stored_version(version: u32) -> Result<i32, LibraryError> {
    i32::try_from(version).map_err(|_| LibraryError::NotFound)
}

pub fn version_number(version: i32) -> Result<u32, LibraryError> {
    u32::try_from(version).map_err(|_| LibraryError::Lab(LabError::StoredValue("version")))
}

fn sees_hidden(caller: &Caller) -> bool {
    caller.holds(MANAGE_LIBRARY)
}

pub(crate) async fn visible_version(
    state: &PluginState,
    caller: &Caller,
    id: &str,
    version: u32,
) -> Result<VersionRow, LibraryError> {
    store::find_version(state.db.pool(), id, stored_version(version)?)
        .await?
        .filter(|row| !row.hidden || sees_hidden(caller))
        .ok_or(LibraryError::NotFound)
}

fn uploaded(lab: &BundleLab) -> Uploaded {
    Uploaded {
        id: lab.manifest.id.clone(),
        version: lab.manifest.version,
        title: lab.manifest.title.trim().to_owned(),
        status: lab.manifest.status,
    }
}

fn file_name(name: Option<&str>) -> String {
    let name = name
        .and_then(|name| name.rsplit(['/', '\\']).next())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("bundle.zip");
    name.chars().take(200).collect()
}

pub(crate) async fn store_files(
    blobs: &dyn BlobStore,
    lab: &BundleLab,
    version: i32,
) -> Result<(), LibraryError> {
    let id = lab.manifest.id.as_str();
    for (name, bytes) in [
        (bundle::MANIFEST, Some(&lab.manifest_bytes)),
        (bundle::STARTER, lab.starter.as_ref()),
        (bundle::SOLUTION, lab.solution.as_ref()),
        (bundle::CHECKS, lab.checks.as_ref()),
    ] {
        if let Some(bytes) = bytes {
            let key = library_key(id, version, name)?;
            blobs.delete(&key).await?;
            blobs.put(&key, bytes.clone()).await?;
        }
    }
    Ok(())
}

struct Sorted {
    added: Vec<(BundleLab, String)>,
    unchanged: Vec<BundleLab>,
}

async fn sort_labs(
    connection: &mut sqlx::PgConnection,
    labs: Vec<BundleLab>,
) -> Result<Sorted, LibraryError> {
    let mut problems = Vec::new();
    let mut sorted = Sorted {
        added: Vec::new(),
        unchanged: Vec::new(),
    };
    for lab in labs {
        let content = lab
            .content_sha256()
            .map_err(|_| LabError::StoredValue("manifest"))?;
        let id = lab.manifest.id.clone();
        let version = stored_version(lab.manifest.version)?;
        let stored = store::stored_versions(&mut *connection, &id).await?;
        match stored.iter().find(|stored| stored.version == version) {
            Some(same) if same.content_sha256 == content => sorted.unchanged.push(lab),
            Some(_) => problems.push(Problem::lab(
                &id,
                format!(
                    "Version {version} of {id} is already in the library with different files. Raise the version in manifest.json to add the change."
                ),
            )),
            None => match stored.last() {
                Some(latest) if latest.version > version => problems.push(Problem::lab(
                    &id,
                    format!(
                        "The library already has version {latest} of {id}; this bundle has version {version}. Raise the version above {latest} to add it.",
                        latest = latest.version
                    ),
                )),
                _ => sorted.added.push((lab, content)),
            },
        }
    }
    if problems.is_empty() {
        Ok(sorted)
    } else {
        Err(LibraryError::Refused(problems))
    }
}

fn count(labs: &[Uploaded]) -> Result<i32, LibraryError> {
    Ok(i32::try_from(labs.len()).map_err(|_| LabError::StoredValue("added"))?)
}

pub async fn upload(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    name: Option<&str>,
    bytes: &[u8],
) -> Result<UploadReport, LibraryError> {
    let entries = zip::read(bytes, &LIMITS)
        .map_err(|error| LibraryError::Refused(vec![Problem::bundle(error.to_string())]))?;
    let labs = bundle::parse(entries).map_err(LibraryError::Refused)?;
    let mut tx = state.db.pool().begin().await?;
    store::serialize_uploads(&mut tx).await?;
    let sorted = sort_labs(&mut tx, labs).await?;
    let at = state.clock.now();
    let report = UploadReport {
        id: Uuid::now_v7(),
        file_name: file_name(name),
        added: sorted.added.iter().map(|(lab, _)| uploaded(lab)).collect(),
        unchanged: sorted.unchanged.iter().map(uploaded).collect(),
    };
    store::insert_upload(
        &mut *tx,
        &NewUpload {
            id: report.id,
            file_name: &report.file_name,
            uploaded_by: caller.user(),
            added: count(&report.added)?,
            unchanged: count(&report.unchanged)?,
            at,
        },
    )
    .await?;
    for (lab, content) in sorted.added {
        let version = stored_version(lab.manifest.version)?;
        store_files(blobs, &lab, version).await?;
        store::insert_lab(&mut *tx, &lab.manifest.id, at).await?;
        store::insert_version(
            &mut *tx,
            &NewVersion {
                library_id: &lab.manifest.id,
                version,
                status: lab.manifest.status,
                manifest: &lab.manifest,
                starter_sha256: lab.starter.as_deref().map(bundle::sha256),
                solution_sha256: lab.solution.as_deref().map(bundle::sha256),
                checks_sha256: lab.checks.as_deref().map(bundle::sha256),
                content_sha256: content,
                change: ChangeKind::Upload,
                created_by: caller.user(),
                upload: Some(report.id),
                restored_from: None,
                at,
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(report)
}

fn wanted(value: Option<&String>) -> Option<String> {
    value
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty())
}

fn same(wanted: Option<String>, value: &str) -> bool {
    wanted.is_none_or(|wanted| value.trim().to_lowercase() == wanted)
}

fn found(manifest: &LibraryManifest, search: Option<String>) -> bool {
    search.is_none_or(|search| {
        [
            manifest.id.as_str(),
            &manifest.title,
            &manifest.domain,
            &manifest.modality,
            &manifest.objective,
            &manifest.program,
            &manifest.course_mapping,
        ]
        .into_iter()
        .chain(manifest.courses.iter().map(String::as_str))
        .any(|text| text.to_lowercase().contains(&search))
    })
}

fn matches(manifest: &LibraryManifest, filters: &Filters) -> bool {
    let course = wanted(filters.course.as_ref());
    course.is_none_or(|course| {
        manifest
            .courses
            .iter()
            .any(|value| value.trim().to_lowercase() == course)
    }) && filters.year.is_none_or(|year| manifest.year == year)
        && filters.track.is_none_or(|track| manifest.track == track)
        && same(wanted(filters.domain.as_ref()), &manifest.domain)
        && same(wanted(filters.level.as_ref()), &manifest.level)
        && found(manifest, wanted(filters.q.as_ref()))
}

pub async fn list(
    state: &PluginState,
    caller: &Caller,
    filters: &Filters,
) -> Result<Listing, LibraryError> {
    let mut facets = Facets::default();
    let mut labs = Vec::new();
    for row in store::latest_versions(state.db.pool()).await? {
        if row.hidden && !sees_hidden(caller) {
            continue;
        }
        let manifest = &row.manifest.0;
        facets.courses.extend(
            manifest
                .courses
                .iter()
                .map(|course| course.trim().to_owned()),
        );
        facets.years.insert(manifest.year);
        facets.tracks.insert(manifest.track);
        facets.domains.insert(manifest.domain.trim().to_owned());
        facets.levels.insert(manifest.level.trim().to_owned());
        if matches(manifest, filters) {
            labs.push(row);
        }
    }
    Ok(Listing { labs, facets })
}

pub async fn preview(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    id: &str,
    version: u32,
) -> Result<Preview, LibraryError> {
    let row = visible_version(state, caller, id, version).await?;
    let versions = store::version_numbers(state.db.pool(), &row.library_id).await?;
    let starter = match row.status {
        Status::Planned => None,
        Status::Ready => {
            let bytes = blobs
                .get(&library_key(&row.library_id, row.version, bundle::STARTER)?)
                .await?;
            Some(notebook::read(&bytes).map_err(|_| LabError::StoredValue("starter"))?)
        }
    };
    Ok(Preview {
        row,
        versions,
        starter,
    })
}

pub(crate) fn lab_manifest(track: Track) -> Result<Manifest, Invalid> {
    let (rung, runtime) = match track {
        Track::Cpu => (Rung::CpuOnly, RuntimeKind::Browser),
        Track::Gpu => (Rung::TrainingSlice, RuntimeKind::Server),
    };
    Manifest::new(
        rung,
        runtime,
        None,
        DEFAULT_INPUT_TOKENS,
        DEFAULT_OUTPUT_TOKENS,
    )
}

async fn copied_files(
    blobs: &dyn BlobStore,
    row: &VersionRow,
) -> Result<Vec<(FileName, Vec<u8>)>, LibraryError> {
    let mut files = Vec::new();
    for (from, to, present) in [
        (bundle::STARTER, NOTEBOOK, row.starter_sha256.is_some()),
        (bundle::SOLUTION, SOLUTION, row.solution_sha256.is_some()),
        (bundle::CHECKS, CHECKS, row.checks_sha256.is_some()),
    ] {
        if present {
            let bytes = blobs
                .get(&library_key(&row.library_id, row.version, from)?)
                .await?;
            files.push((FileName::parse(to)?, bytes));
        }
    }
    Ok(files)
}

pub async fn use_lab(
    state: &PluginState,
    blobs: &dyn BlobStore,
    acting: &Acting<'_>,
    choice: &Choice<'_>,
) -> Result<LabId, LibraryError> {
    if !acting.caller.holds(CREATE) {
        return Err(LibraryError::CannotCreate);
    }
    let row = visible_version(state, acting.caller, choice.id, choice.version).await?;
    let manifest = &row.manifest.0;
    if row.status == Status::Planned {
        return Err(LibraryError::Planned(manifest.id.clone()));
    }
    let lab = Lab {
        id: LabId::generate(),
        slug: LabSlug::parse(choice.slug)?,
        title: LabTitle::parse(choice.title)?,
        summary: Summary::parse(&manifest.summary())?,
    };
    let copy = LibraryCopy {
        id: row.library_id.clone(),
        version: row.version,
        files: copied_files(blobs, &row).await?,
    };
    labs::create_lab(
        state,
        acting,
        &lab,
        &lab_manifest(manifest.track)?,
        Some((blobs, &copy)),
    )
    .await?;
    Ok(lab.id)
}

fn dataset_text(manifest: &LibraryManifest) -> String {
    manifest.dataset.as_ref().map_or_else(
        || "None".to_owned(),
        |dataset| {
            format!(
                "{}, {} licence, from {}, in notebooks at ~/datasets/{}/",
                dataset.name, dataset.licence, dataset.source_url, dataset.library_slug
            )
        },
    )
}

fn numbered(lines: &[String]) -> String {
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| format!("{}. {line}", index + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn fields(manifest: &LibraryManifest) -> Vec<(&'static str, String)> {
    let status = match manifest.status {
        Status::Ready => "Ready",
        Status::Planned => "Planned",
    };
    let track = match manifest.track {
        Track::Cpu => "CPU",
        Track::Gpu => "GPU",
    };
    vec![
        ("Title", manifest.title.clone()),
        ("Status", status.to_owned()),
        ("Track", track.to_owned()),
        ("Domain", manifest.domain.clone()),
        ("Modality", manifest.modality.clone()),
        ("Year", format!("Year {}", manifest.year)),
        ("Level", manifest.level.clone()),
        ("Time", manifest.time.clone()),
        ("Courses", manifest.courses.join(", ")),
        ("Course mapping", manifest.course_mapping.clone()),
        ("Program", manifest.program.clone()),
        ("Dataset", dataset_text(manifest)),
        ("Objective", manifest.objective.clone()),
        ("Steps", numbered(&manifest.steps)),
        ("Expected output", manifest.expected_output.clone()),
        (
            "Assessment",
            manifest
                .assessment
                .iter()
                .map(|criterion| format!("{}: {} marks", criterion.criterion, criterion.points))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    ]
}

pub async fn compare(
    state: &PluginState,
    caller: &Caller,
    id: &str,
    (from, to): (u32, u32),
) -> Result<Comparison, LibraryError> {
    let before = visible_version(state, caller, id, from).await?;
    let after = visible_version(state, caller, id, to).await?;
    let changes = fields(&before.manifest.0)
        .into_iter()
        .zip(fields(&after.manifest.0))
        .filter(|((_, before), (_, after))| before != after)
        .map(|((field, before), (_, after))| Change {
            field,
            before,
            after,
        })
        .collect();
    Ok(Comparison {
        title: after.manifest.0.title.clone(),
        changes,
        starter_changed: before.starter_sha256 != after.starter_sha256,
        solution_changed: before.solution_sha256 != after.solution_sha256,
        checks_changed: before.checks_sha256 != after.checks_sha256,
    })
}

pub async fn hide(
    state: &PluginState,
    caller: &Caller,
    id: &str,
    hidden: bool,
) -> Result<(), LibraryError> {
    let at = state.clock.now();
    let mut tx = state.db.pool().begin().await?;
    if !store::set_hidden(&mut *tx, id, hidden, at).await? {
        return Err(LibraryError::NotFound);
    }
    store::insert_visibility(&mut *tx, id, hidden, caller.user(), at).await?;
    tx.commit().await?;
    Ok(())
}

pub struct Upload {
    pub row: UploadRow,
    pub uploaded_by: Option<String>,
}

pub async fn uploads(state: &PluginState) -> Result<Vec<Upload>, LibraryError> {
    let rows = store::uploads(state.db.pool()).await?;
    let names: HashMap<Uuid, String> = accounts::users(state.db.pool())
        .await
        .map_err(LabError::from)?
        .into_iter()
        .map(|user| (user.id.as_uuid(), user.display_name))
        .collect();
    Ok(rows
        .into_iter()
        .map(|row| Upload {
            uploaded_by: names.get(&row.uploaded_by).cloned(),
            row,
        })
        .collect())
}
