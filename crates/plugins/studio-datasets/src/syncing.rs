use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration as Wait;

use axum::body::Body;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use studio_compute::labels::Labels;
use studio_compute::names::{ClaimName, LabelKey, LabelValue, WorkloadName};
use studio_compute::provider::{ComputeError, ComputeProvider};
use studio_compute::workload::{ClaimMount, WorkloadKind, WorkloadPhase, WorkloadSpec};
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::events::NotificationRequested;
use studio_plugin::{IdempotencyKey, Job, PluginState, UserId};
use studio_ports::value::InvalidValue;
use time::{Duration, OffsetDateTime};
use url::Url;
use uuid::Uuid;

use crate::config::Settings;
use crate::domain::Kind;
use crate::drive::random_state;
use crate::error::DatasetsError;
use crate::service::{Desk, Outcome, count, unsigned};
use crate::store::{self, SyncRow};
use crate::sync::{
    self, Act, DatasetFacts, Finished, MAX_ATTEMPTS, Phase, Progress, SyncStatus, Target, Targets,
    VersionFacts, Wanted,
};
use crate::view::SyncView;

pub const SYNC_PATH: &str = "/api/datasets/sync/files";
const SOURCE_PATH: &str = "api/datasets/sync/files";
const SYNC_LABEL: &str = "studio.reva.edu.in/dataset-sync";
const CLAIM_MOUNT: &str = "/claim";
const AIDAPTIV_MOUNT: &str = "/data/datasets";
const WORKLOAD_PREFIX: &str = "dataset-sync-";
const MEMORY_MIB: u32 = 256;
const COPY_SECONDS: i64 = 6 * 60 * 60;
const COPY_DEADLINE: Wait = Wait::from_secs(6 * 60 * 60);
const LATE_BY: Duration = Duration::minutes(10);
const CLUSTER_TIMEOUT: Wait = Wait::from_secs(20);
const PASS_EVERY: Duration = Duration::seconds(30);
const MAX_RUNNING: usize = 4;
const MAX_REASON_CHARS: usize = 500;
const SCRIPT: &str = r#"import os, shutil, sys, tarfile, urllib.request
root = "/claim"
target = os.path.normpath(os.path.join(root, os.environ["TARGET"]))
if os.path.commonpath([root, target]) != root or target == root:
    sys.exit("the target folder is outside the claim")
def tidy(path):
    shutil.rmtree(path, ignore_errors=True)
if os.environ["ACTION"] == "remove":
    tidy(target)
    try:
        os.rmdir(os.path.dirname(target))
    except OSError:
        pass
    sys.exit(0)
partial = target + ".partial"
tidy(partial)
os.makedirs(partial)
request = urllib.request.Request(os.environ["SOURCE"], headers={"Authorization": "Bearer " + os.environ["SYNC_TOKEN"]})
with urllib.request.urlopen(request, timeout=120) as reply, tarfile.open(fileobj=reply, mode="r|") as archive:
    archive.extractall(partial, filter="data")
files = 0
size = 0
for folder, _, names in os.walk(partial):
    for name in names:
        files += 1
        size += os.path.getsize(os.path.join(folder, name))
if files != int(os.environ["EXPECT_FILES"]) or size != int(os.environ["EXPECT_BYTES"]):
    tidy(partial)
    sys.exit("copied %d files and %d bytes but the studio holds %s files and %s bytes" % (files, size, os.environ["EXPECT_FILES"], os.environ["EXPECT_BYTES"]))
tidy(target)
os.rename(partial, target)
"#;

pub struct SyncAccess {
    pub compute: Arc<dyn ComputeProvider>,
    pub public_url: Url,
}

pub(crate) struct Mirror {
    compute: Arc<dyn ComputeProvider>,
    source: Url,
}

impl Mirror {
    pub(crate) fn new(access: SyncAccess) -> Result<Self, url::ParseError> {
        let mut base = access.public_url;
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        Ok(Self {
            compute: access.compute,
            source: base.join(SOURCE_PATH)?,
        })
    }
}

#[derive(Serialize, Deserialize, Default)]
pub(crate) struct SyncPass {
    #[serde(default)]
    pub(crate) everything: bool,
}

impl Job for SyncPass {
    const KIND: &'static str = "datasets.sync";
}

pub(crate) fn targets(desk: &Desk) -> Targets {
    let configured = configured(&desk.settings);
    let mirrored = desk.mirror.is_some();
    Targets {
        cluster: mirrored && configured.cluster,
        aidaptiv: mirrored && configured.aidaptiv,
    }
}

static BACKFILL_ASKED: AtomicBool = AtomicBool::new(false);
const BACKFILL_KEY: &str = "datasets-copy-everything-1";

pub(crate) async fn ask_for_backfill(state: &PluginState, desk: &Desk) {
    if targets(desk).on().is_empty() || BACKFILL_ASKED.swap(true, Ordering::Relaxed) {
        return;
    }
    let Ok(key) = IdempotencyKey::new(BACKFILL_KEY) else {
        return;
    };
    let pass = SyncPass { everything: true };
    if let Err(error) = state.jobs.enqueue(&pass, &key).await {
        BACKFILL_ASKED.store(false, Ordering::Relaxed);
        tracing::warn!(%error, "the first copy of every dataset could not be queued");
    }
}

pub(crate) fn configured(settings: &Settings) -> Targets {
    Targets {
        cluster: settings.claim.is_some(),
        aidaptiv: settings.aidaptiv_claim.is_some(),
    }
}

fn names(targets: Targets) -> Vec<String> {
    targets
        .on()
        .into_iter()
        .map(|target| target.as_str().to_owned())
        .collect()
}

pub(crate) fn progress_of(row: &SyncRow) -> Option<Progress> {
    Some(Progress {
        want: Act::parse(&row.want)?,
        phase: Phase::parse(&row.state, row.running.as_deref())?,
        attempts: u32::try_from(row.attempts).ok()?,
    })
}

fn apply(row: &mut SyncRow, progress: Progress, now: OffsetDateTime) {
    progress.want.as_str().clone_into(&mut row.want);
    progress.phase.as_str().clone_into(&mut row.state);
    row.running = progress.phase.running().map(|act| act.as_str().to_owned());
    row.attempts = i32::try_from(progress.attempts).unwrap_or(i32::MAX);
    if row.running.is_none() {
        row.workload = None;
        row.token_hash = None;
        row.started_at = None;
    }
    row.updated_at = now;
}

fn fresh_row(dataset: Uuid, wanted: &Wanted, now: OffsetDateTime) -> SyncRow {
    let mut row = SyncRow {
        target: wanted.target.as_str().to_owned(),
        path: wanted.path.clone(),
        dataset_id: dataset,
        version: 0,
        folder: String::new(),
        bytes: 0,
        files: 0,
        want: String::new(),
        state: String::new(),
        running: None,
        workload: None,
        token_hash: None,
        attempts: 0,
        error: None,
        next_at: now,
        started_at: None,
        updated_at: now,
    };
    describe(&mut row, &wanted.version);
    apply(&mut row, Progress::wanting(Act::Copy), now);
    row
}

fn describe(row: &mut SyncRow, version: &VersionFacts) {
    row.version = i32::try_from(version.version).unwrap_or(i32::MAX);
    row.folder.clone_from(&version.folder);
    row.bytes = i64::try_from(version.bytes).unwrap_or(i64::MAX);
    row.files = i32::try_from(version.files).unwrap_or(i32::MAX);
}

pub(crate) async fn reconcile(
    connection: &mut PgConnection,
    targets: Targets,
    dataset: Uuid,
    now: OffsetDateTime,
) -> Outcome<bool> {
    let on = targets.on();
    if on.is_empty() {
        return Ok(false);
    }
    let facts = store::sync_facts(&mut *connection, dataset).await?;
    let versions: Vec<VersionFacts> = match &facts {
        Some(_) => store::versions(&mut *connection, dataset)
            .await?
            .into_iter()
            .map(|row| VersionFacts {
                version: count(row.version),
                folder: row.folder,
                bytes: unsigned(row.bytes),
                files: count(row.files),
            })
            .collect(),
        None => Vec::new(),
    };
    let wanted = facts.as_ref().map_or_else(Vec::new, |facts| {
        sync::wanted(
            &DatasetFacts {
                kind: Kind::parse(&facts.kind),
                hidden: facts.hidden,
                slug: &facts.slug,
                marked: facts.marked,
                versions: &versions,
            },
            targets,
        )
    });
    let (wanted_targets, wanted_paths): (Vec<String>, Vec<String>) = wanted
        .iter()
        .map(|wanted| (wanted.target.as_str().to_owned(), wanted.path.clone()))
        .unzip();
    let mut existing: BTreeMap<(String, String), SyncRow> =
        store::syncs_for_update(&mut *connection, dataset, &wanted_targets, &wanted_paths)
            .await?
            .into_iter()
            .map(|row| ((row.target.clone(), row.path.clone()), row))
            .collect();
    let mut changed = false;
    for wanted in &wanted {
        let key = (wanted.target.as_str().to_owned(), wanted.path.clone());
        let row = match existing.remove(&key) {
            None => fresh_row(dataset, wanted, now),
            Some(mut row) => {
                let progress = progress_of(&row).unwrap_or(Progress::wanting(Act::Remove));
                let next = progress.rewant(Act::Copy);
                if next == progress && row.dataset_id == dataset {
                    continue;
                }
                row.dataset_id = dataset;
                describe(&mut row, &wanted.version);
                apply(&mut row, next, now);
                row.next_at = now;
                row
            }
        };
        store::save_sync(&mut *connection, &row).await?;
        changed = true;
    }
    for mut row in existing.into_values() {
        let enabled = Target::parse(&row.target).is_some_and(|target| on.contains(&target));
        if row.dataset_id != dataset || !enabled {
            continue;
        }
        let progress = progress_of(&row).unwrap_or(Progress::wanting(Act::Copy));
        let next = progress.rewant(Act::Remove);
        if next == progress {
            continue;
        }
        apply(&mut row, next, now);
        row.next_at = now;
        store::save_sync(&mut *connection, &row).await?;
        changed = true;
    }
    if changed {
        schedule(&mut *connection, now, &format!("now-{}", Uuid::now_v7())).await?;
    }
    Ok(changed)
}

async fn schedule(
    executor: impl sqlx::PgExecutor<'_>,
    at: OffsetDateTime,
    key: &str,
) -> Outcome<()> {
    let payload = serde_json::to_value(SyncPass::default())
        .map_err(|error| DatasetsError::Invalid(error.to_string()))?;
    studio_db::store::enqueue_job(
        executor,
        &NewJob {
            id: JobId::generate(),
            kind: SyncPass::KIND,
            idempotency_key: key,
            payload: &payload,
            max_attempts: SyncPass::MAX_ATTEMPTS,
            run_at: at,
        },
    )
    .await?;
    Ok(())
}

pub(crate) async fn run_pass(state: &PluginState, desk: &Desk, pass: &SyncPass) -> Outcome<()> {
    let Some(mirror) = &desk.mirror else {
        return Ok(());
    };
    let on = names(targets(desk));
    if on.is_empty() {
        return Ok(());
    }
    let pool = state.db.pool();
    if pass.everything {
        for dataset in store::datasets_to_reconcile(pool).await? {
            let mut transaction = pool.begin().await?;
            reconcile(&mut transaction, targets(desk), dataset, state.clock.now()).await?;
            transaction.commit().await?;
        }
    }
    let mut still_running = 0;
    for row in store::running_syncs(pool, &on).await? {
        if !check(state, desk, mirror, &row).await? {
            still_running += 1;
        }
    }
    start_due(state, desk, mirror, &on, still_running).await?;
    schedule_next(state, &on).await
}

fn late(started: Option<OffsetDateTime>, now: OffsetDateTime) -> bool {
    started.is_some_and(|started| started + Duration::seconds(COPY_SECONDS) + LATE_BY < now)
}

async fn check(state: &PluginState, desk: &Desk, mirror: &Mirror, row: &SyncRow) -> Outcome<bool> {
    let Some(name) = row.workload.as_deref() else {
        return Ok(false);
    };
    let now = state.clock.now();
    let Ok(workload) = WorkloadName::new(name) else {
        let reason = "The copy job has a name the cluster cannot use.";
        finish(state.db.pool(), name, false, reason, now).await?;
        return Ok(true);
    };
    let namespace = &desk.settings.namespace;
    let looked = tokio::time::timeout(
        CLUSTER_TIMEOUT,
        mirror.compute.workload(namespace, &workload),
    )
    .await;
    let outcome = match looked {
        Ok(Ok(Some(found))) => match found.phase {
            WorkloadPhase::Succeeded => Some((true, String::new())),
            WorkloadPhase::Failed(reason) => Some((false, found.report.unwrap_or(reason))),
            WorkloadPhase::Pending | WorkloadPhase::Running | WorkloadPhase::Terminating => {
                late(row.started_at, now).then(|| {
                    (
                        false,
                        "The copy took longer than six hours and was stopped.".to_owned(),
                    )
                })
            }
        },
        Ok(Ok(None)) => Some((
            false,
            "The copy job is no longer on the cluster.".to_owned(),
        )),
        Ok(Err(error)) => {
            tracing::warn!(%error, workload = name, "a dataset copy could not be checked");
            None
        }
        Err(_) => {
            tracing::warn!(
                workload = name,
                "the cluster did not answer about a dataset copy"
            );
            None
        }
    };
    let Some((succeeded, reason)) = outcome else {
        return Ok(false);
    };
    if let Some((dataset, target, path)) =
        finish(state.db.pool(), name, succeeded, &reason, now).await?
    {
        tell_owner_ready(state, dataset, &target, &path).await;
    }
    let removed = tokio::time::timeout(
        CLUSTER_TIMEOUT,
        mirror
            .compute
            .delete_workload(namespace, &workload, Wait::ZERO),
    )
    .await;
    if !matches!(removed, Ok(Ok(()))) {
        tracing::warn!(
            workload = name,
            "a finished dataset copy job could not be removed"
        );
    }
    Ok(true)
}

async fn finish(
    pool: &PgPool,
    workload: &str,
    succeeded: bool,
    reason: &str,
    now: OffsetDateTime,
) -> Outcome<Option<(Uuid, String, String)>> {
    let mut transaction = pool.begin().await?;
    let Some(mut row) = store::sync_by_workload_for_update(&mut *transaction, workload).await?
    else {
        return Ok(None);
    };
    let Some(progress) = progress_of(&row) else {
        return Ok(None);
    };
    let mut ready = None;
    match progress.finish(succeeded) {
        Finished::Forget => store::forget_sync(&mut *transaction, &row.target, &row.path).await?,
        Finished::Keep(next) => {
            apply(&mut row, next, now);
            if next.phase == Phase::Failed {
                row.error = Some(short(reason));
                row.next_at = now + sync::retry_after(next.attempts);
            } else {
                row.error = None;
                row.next_at = now;
            }
            if next.status() == SyncStatus::Ready {
                ready = Some((row.dataset_id, row.target.clone(), row.path.clone()));
            }
            store::save_sync(&mut *transaction, &row).await?;
        }
    }
    transaction.commit().await?;
    Ok(ready)
}

const READY_TOPIC: &str = "datasets.ready";

async fn tell_owner_ready(state: &PluginState, dataset: Uuid, target: &str, path: &str) {
    let entry = match store::entry(state.db.pool(), Uuid::nil(), dataset).await {
        Ok(Some(entry)) => entry,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(%error, %dataset, "the owner of a ready dataset could not be read");
            return;
        }
    };
    state.publish(&NotificationRequested {
        recipient: UserId::from_uuid(entry.owner_id),
        topic: READY_TOPIC,
        reference: format!("{target}:{path}"),
        facts: BTreeMap::from([
            ("dataset", entry.name),
            (
                "place",
                if target == "aidaptiv" {
                    "aiDAPTIV".to_owned()
                } else {
                    "GPU jobs".to_owned()
                },
            ),
        ]),
    });
}

fn short(reason: &str) -> String {
    let reason = reason.trim();
    if reason.is_empty() {
        return "The copy job stopped without saying why.".to_owned();
    }
    reason.chars().take(MAX_REASON_CHARS).collect()
}

async fn start_due(
    state: &PluginState,
    desk: &Desk,
    mirror: &Mirror,
    on: &[String],
    running: usize,
) -> Outcome<()> {
    let room = MAX_RUNNING.saturating_sub(running);
    if room == 0 {
        return Ok(());
    }
    let now = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    let due = store::due_syncs_for_update(
        &mut *transaction,
        on,
        now,
        i32::try_from(MAX_ATTEMPTS).unwrap_or(i32::MAX),
        i64::try_from(room).unwrap_or(1),
    )
    .await?;
    let mut started = Vec::new();
    for mut row in due {
        let Some(next) = progress_of(&row).and_then(Progress::start) else {
            continue;
        };
        let token = match next.want {
            Act::Copy => Some(random_state()?),
            Act::Remove => None,
        };
        apply(&mut row, next, now);
        row.workload = Some(format!("{WORKLOAD_PREFIX}{}", Uuid::now_v7().simple()));
        row.token_hash = token.as_deref().map(token_hash);
        row.started_at = Some(now);
        store::save_sync(&mut *transaction, &row).await?;
        started.push((row, next.want, token));
    }
    transaction.commit().await?;
    for (row, act, token) in started {
        let Some(name) = row.workload.as_deref() else {
            continue;
        };
        let failure = match workload_spec(&desk.settings, mirror, &row, act, token.as_deref()) {
            Err(error) => Some(format!("The copy job could not be described: {error}")),
            Ok(spec) => {
                match tokio::time::timeout(CLUSTER_TIMEOUT, mirror.compute.create_workload(&spec))
                    .await
                {
                    Ok(Ok(_) | Err(ComputeError::AlreadyExists { .. })) | Err(_) => None,
                    Ok(Err(error)) => Some(format!("The cluster refused the copy job: {error}")),
                }
            }
        };
        if let Some(reason) = failure {
            tracing::warn!(workload = name, %reason, "a dataset copy could not start");
            finish(state.db.pool(), name, false, &reason, now).await?;
        }
    }
    Ok(())
}

async fn schedule_next(state: &PluginState, on: &[String]) -> Outcome<()> {
    let Some(next) = store::next_sync_at(
        state.db.pool(),
        on,
        i32::try_from(MAX_ATTEMPTS).unwrap_or(i32::MAX),
    )
    .await?
    else {
        return Ok(());
    };
    let soonest = state.clock.now() + PASS_EVERY;
    let at = if next > soonest { next } else { soonest };
    let bucket = at.unix_timestamp().div_euclid(PASS_EVERY.whole_seconds());
    schedule(state.db.pool(), at, &format!("at-{bucket}")).await
}

fn invalid(what: &'static str, value: &str, rule: &'static str) -> InvalidValue {
    InvalidValue::new(what, value.to_owned(), rule)
}

pub(crate) fn workload_spec(
    settings: &Settings,
    mirror: &Mirror,
    row: &SyncRow,
    act: Act,
    token: Option<&str>,
) -> Result<WorkloadSpec, InvalidValue> {
    let target = Target::parse(&row.target)
        .ok_or_else(|| invalid("sync target", &row.target, "it must be cluster or aidaptiv"))?;
    if !sync::is_safe_path(&row.path) {
        return Err(invalid(
            "sync path",
            &row.path,
            "it must be lowercase folder names joined by '/'",
        ));
    }
    let claim = match target {
        Target::Cluster => settings.claim.clone(),
        Target::Aidaptiv => settings.aidaptiv_claim.clone(),
    }
    .ok_or_else(|| invalid("sync target", &row.target, "its claim is turned off"))?;
    let name = row.workload.as_deref().unwrap_or_default();
    let mut env = BTreeMap::from([
        ("ACTION".to_owned(), act.as_str().to_owned()),
        ("TARGET".to_owned(), row.path.clone()),
    ]);
    if let (Act::Copy, Some(token)) = (act, token) {
        env.insert("SOURCE".to_owned(), mirror.source.to_string());
        env.insert("SYNC_TOKEN".to_owned(), token.to_owned());
        env.insert("EXPECT_FILES".to_owned(), row.files.to_string());
        env.insert("EXPECT_BYTES".to_owned(), row.bytes.to_string());
    }
    Ok(WorkloadSpec {
        namespace: settings.namespace.clone(),
        name: WorkloadName::new(name)?,
        kind: WorkloadKind::BatchJob,
        image: settings.helper_image.clone(),
        command: vec!["python3".to_owned(), "-c".to_owned(), SCRIPT.to_owned()],
        labels: Labels::new().with(
            LabelKey::new(SYNC_LABEL)?,
            LabelValue::new(target.as_str())?,
        ),
        gpu: None,
        pinned_node: match target {
            Target::Cluster => None,
            Target::Aidaptiv => Some(settings.aidaptiv_node.clone()),
        },
        memory_mib: NonZeroU32::new(MEMORY_MIB).unwrap_or(NonZeroU32::MIN),
        env,
        volumes: vec![ClaimMount {
            claim: ClaimName::new(claim)?,
            mount_path: CLAIM_MOUNT.to_owned(),
            sub_path: None,
            read_only: false,
        }],
        deadline: Some(COPY_DEADLINE),
    })
}

pub(crate) fn token_hash(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

fn bearer(token: &str) -> Option<&str> {
    let token = token.trim();
    (token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(token)
}

fn oldest_start(now: OffsetDateTime) -> OffsetDateTime {
    now - Duration::seconds(COPY_SECONDS)
}

pub async fn sync_token_owner(
    pool: &PgPool,
    token: &str,
    now: OffsetDateTime,
) -> Result<Option<Uuid>, sqlx::Error> {
    let Some(token) = bearer(token) else {
        return Ok(None);
    };
    store::sync_token_owner(pool, &token_hash(token), oldest_start(now)).await
}

pub(crate) async fn files(state: &PluginState, desk: &Desk, token: &str) -> Outcome<Body> {
    let token = bearer(token).ok_or(DatasetsError::NotFound)?;
    let oldest = oldest_start(state.clock.now());
    let row = store::copying_sync_by_token(state.db.pool(), &token_hash(token))
        .await?
        .filter(|row| row.started_at.is_some_and(|started| started > oldest))
        .ok_or(DatasetsError::NotFound)?;
    let folder = sync::cluster_path(&row.folder).ok_or(DatasetsError::NotFound)?;
    Ok(Body::from_stream(desk.shelf.archive(&folder)))
}

pub(crate) async fn retry(state: &PluginState, desk: &Desk, dataset: Uuid) -> Outcome<()> {
    let now = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    let retried = store::retry_syncs(&mut *transaction, dataset, now).await?;
    let changed = reconcile(&mut transaction, targets(desk), dataset, now).await?;
    if retried > 0 && !changed {
        schedule(&mut *transaction, now, &format!("now-{}", Uuid::now_v7())).await?;
    }
    transaction.commit().await?;
    Ok(())
}

pub(crate) fn views(rows: &[SyncRow], show_reason: bool) -> HashMap<(Target, i32), SyncView> {
    rows.iter()
        .filter_map(|row| {
            let target = Target::parse(&row.target)?;
            let status = progress_of(row)?.status();
            if status == SyncStatus::Removing {
                return None;
            }
            Some((
                (target, row.version),
                SyncView {
                    status,
                    words: status.words(target).to_owned(),
                    reason: if show_reason { row.error.clone() } else { None },
                    path: (target == Target::Aidaptiv)
                        .then(|| format!("{AIDAPTIV_MOUNT}/{}", row.path)),
                },
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::sync::Arc;

    use studio_compute::fakes::InMemoryCompute;
    use studio_compute::workload::WorkloadKind;
    use studio_ports::gpu::NodeName;
    use time::OffsetDateTime;
    use url::Url;
    use uuid::Uuid;

    use super::{Mirror, SyncAccess, bearer, late, token_hash, workload_spec};
    use crate::config::{DatasetsConfig, Settings};
    use crate::store::SyncRow;
    use crate::sync::Act;

    fn settings() -> Result<Settings, Box<dyn Error>> {
        let config: DatasetsConfig = serde_json::from_value(serde_json::json!({
            "root": "/var/lib/reva-studio/datasets",
        }))?;
        Ok(Settings::try_from(config)?)
    }

    fn mirror() -> Result<Mirror, Box<dyn Error>> {
        Ok(Mirror::new(SyncAccess {
            compute: Arc::new(InMemoryCompute::new([])),
            public_url: Url::parse("https://rivo.example.edu")?,
        })?)
    }

    fn row(target: &str, path: &str) -> SyncRow {
        SyncRow {
            target: target.to_owned(),
            path: path.to_owned(),
            dataset_id: Uuid::nil(),
            version: 2,
            folder: path.to_owned(),
            bytes: 20,
            files: 2,
            want: "copy".to_owned(),
            state: "running".to_owned(),
            running: Some("copy".to_owned()),
            workload: Some("dataset-sync-1".to_owned()),
            token_hash: None,
            attempts: 0,
            error: None,
            next_at: OffsetDateTime::UNIX_EPOCH,
            started_at: Some(OffsetDateTime::UNIX_EPOCH),
            updated_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn the_aidaptiv_copy_is_pinned_to_its_node_and_writes_only_its_claim()
    -> Result<(), Box<dyn Error>> {
        let settings = settings()?;
        let spec = workload_spec(
            &settings,
            &mirror()?,
            &row("aidaptiv", "studio/quiz-answers/v2"),
            Act::Copy,
            Some("secret"),
        )?;

        assert_eq!(spec.kind, WorkloadKind::BatchJob);
        assert_eq!(spec.namespace.as_str(), "reva-finetune");
        assert_eq!(
            spec.pinned_node.as_ref().map(NodeName::as_str),
            Some("worker-1")
        );
        assert_eq!(spec.volumes.len(), 1);
        assert_eq!(
            spec.volumes.first().map(|mount| mount.claim.as_str()),
            Some("finetune-datasets")
        );
        assert_eq!(
            spec.env.get("SOURCE").map(String::as_str),
            Some("https://rivo.example.edu/api/datasets/sync/files")
        );
        assert_eq!(
            spec.env.get("TARGET").map(String::as_str),
            Some("studio/quiz-answers/v2")
        );
        assert_eq!(spec.env.get("EXPECT_FILES").map(String::as_str), Some("2"));
        assert!(spec.gpu.is_none());
        Ok(())
    }

    #[test]
    fn the_cluster_copy_runs_anywhere_and_a_removal_carries_no_token() -> Result<(), Box<dyn Error>>
    {
        let settings = settings()?;
        let folder = "0193a1c4-5b6e-7c00-8d00-0000000000d1/v2";
        let spec = workload_spec(
            &settings,
            &mirror()?,
            &row("cluster", folder),
            Act::Remove,
            None,
        )?;

        assert!(spec.pinned_node.is_none());
        assert_eq!(
            spec.volumes.first().map(|mount| mount.claim.as_str()),
            Some("studio-datasets")
        );
        assert_eq!(spec.env.get("ACTION").map(String::as_str), Some("remove"));
        assert!(!spec.env.contains_key("SYNC_TOKEN"));
        Ok(())
    }

    #[test]
    fn a_path_that_leaves_the_claim_is_never_sent_to_the_cluster() -> Result<(), Box<dyn Error>> {
        let settings = settings()?;
        let mirror = mirror()?;
        for path in ["../etc", "studio/../../root", "/claim/x", "studio/x/v1/.."] {
            assert!(
                workload_spec(&settings, &mirror, &row("aidaptiv", path), Act::Copy, None).is_err(),
                "{path} was accepted"
            );
        }
        Ok(())
    }

    #[test]
    fn only_well_formed_tokens_are_looked_up() {
        let token = "ab".repeat(32);
        assert_eq!(bearer(&token), Some(token.as_str()));
        assert_eq!(bearer("short"), None);
        assert_eq!(bearer(&"zz".repeat(32)), None);
        assert_eq!(token_hash("abc").len(), 64);
        assert_ne!(token_hash("abc"), token_hash("abd"));
    }

    #[test]
    fn a_copy_is_late_only_after_its_deadline() {
        let start = OffsetDateTime::UNIX_EPOCH;
        assert!(!late(Some(start), start + time::Duration::hours(6)));
        assert!(late(Some(start), start + time::Duration::hours(7)));
        assert!(!late(None, start + time::Duration::hours(7)));
    }
}
