use std::collections::HashMap;
use std::future::Future;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use studio_compute::names::{ClaimName, ImageRef, Namespace, WorkloadName};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::ClaimMount;
use studio_plugin::{Caller, PluginState, UserId};
use studio_ports::datasets::{DatasetError, DatasetLibrary, DatasetSlug};
use studio_ports::roster::PersonId;
use uuid::Uuid;

use crate::admission;
use crate::bookings::BookedShares;
use crate::config::Settings;
use crate::domain::{self, Change, JobState, Refusal};
use crate::error::QueueError;
use crate::spec::{self, Experiment, JobId, STOP_GRACE};
use crate::store::{self, NewJob, TrackedJob};
use crate::view::{Board, JobView, WaitingList};

pub(crate) const OUTBOUND_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_NAME_CHARS: usize = 80;
const MAX_FOLDER_CHARS: usize = 63;
const MAX_COMMAND_CHARS: usize = 4096;
const MAX_DATASETS: usize = 8;
const DATASET_ROOT: &str = "/datasets";

pub(crate) struct Experiments {
    pub(crate) settings: Settings,
    pub(crate) compute: Arc<dyn ComputeProvider>,
    pub(crate) bookings: Arc<dyn BookedShares>,
    pub(crate) library: Arc<dyn DatasetLibrary>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct JobRequest {
    name: String,
    image: String,
    command: Vec<String>,
    gpu_shares: u32,
    max_run_hours: u32,
    checkpoint_folder: String,
    #[serde(default)]
    datasets: Vec<String>,
}

pub(crate) async fn board(
    state: &PluginState,
    desk: &Experiments,
    caller: &Caller,
) -> Result<Board, QueueError> {
    let owner = caller.user().as_uuid();
    let pool = state.db.pool();
    let pass = admission::look(state, desk).await?;
    admission::schedule(pool, state.clock.now()).await?;
    let jobs = store::jobs_of(pool, owner)
        .await?
        .into_iter()
        .map(|row| JobView::new(row, pass.pool))
        .collect();
    Ok(Board::new(
        &desk.settings,
        caller.user(),
        jobs,
        store::windows_of(pool, owner, state.clock.now()).await?,
        pass.pool.map(|pool| pool.free),
        pass.cluster_reachable,
    ))
}

pub(crate) async fn waiting(
    state: &PluginState,
    desk: &Experiments,
) -> Result<WaitingList, QueueError> {
    let pool = state.db.pool();
    let pass = admission::look(state, desk).await?;
    admission::schedule(pool, state.clock.now()).await?;
    let names: HashMap<Uuid, String> = studio_auth::service::users(pool)
        .await?
        .into_iter()
        .map(|user| (user.id.as_uuid(), user.display_name))
        .collect();
    Ok(WaitingList::new(
        &names,
        store::waiting_jobs(pool).await?,
        pass.pool,
    ))
}

pub(crate) async fn submit(
    state: &PluginState,
    desk: &Experiments,
    caller: &Caller,
    request: JobRequest,
) -> Result<JobId, QueueError> {
    let settings = &desk.settings;
    let name = request.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(QueueError::Invalid(format!(
            "Give the job a name of 1 to {MAX_NAME_CHARS} characters, such as resnet-baseline."
        )));
    }
    let image = settings.image(&request.image).ok_or_else(|| {
        QueueError::Invalid(format!(
            "{} is not one of the allowed container images. Choose one from the list.",
            request.image
        ))
    })?;
    check_command(&request.command)?;
    check_folder(&request.checkpoint_folder)?;
    let gpu_shares = shares(settings, request.gpu_shares)?;
    let max_run_hours = run_hours(settings, request.max_run_hours)?;
    let owner = caller.user();
    let datasets = chosen_datasets(&request.datasets)?;
    let mounts = dataset_mounts(desk, owner, &datasets).await?;
    let now = state.clock.now();
    let windows = store::approved_windows(state.db.pool(), owner.as_uuid(), now).await?;
    domain::admit(
        gpu_shares,
        hours(max_run_hours),
        &windows,
        now,
        settings.offset,
    )?;
    domain::require_gpu_time(
        gpu_shares,
        max_run_hours,
        desk.bookings.gpu_minutes_left(owner.as_uuid()).await?,
    )?;
    let id = JobId::generate();
    let checkpoint_dir = spec::checkpoint_dir(settings, owner, &request.checkpoint_folder);
    let workload = spec::workload(
        &Experiment {
            id,
            attempt: 1,
            owner,
            image,
            command: &request.command,
            gpu_shares,
            max_run_hours,
            checkpoint_dir: &checkpoint_dir,
            datasets: &mounts,
        },
        settings,
    )
    .map_err(QueueError::Spec)?;
    let recorded = store::insert_job(
        state.db.pool(),
        &NewJob {
            id,
            owner: owner.as_uuid(),
            name,
            image: image.as_str(),
            command: &request.command,
            gpu_shares: column_integer(gpu_shares.get())?,
            max_run_hours: column_integer(max_run_hours.get())?,
            checkpoint_dir: &checkpoint_dir,
            namespace: settings.namespace.as_str(),
            job_spec: &spec::manifest(&workload),
            datasets: &datasets,
            queued_at: now,
        },
    )
    .await;
    if let Err(error) = recorded {
        return Err(if store::is_folder_in_use(&error) {
            Refusal::FolderBusy {
                folder: checkpoint_dir,
            }
            .into()
        } else {
            error.into()
        });
    }
    admission::run(state, desk).await?;
    Ok(id)
}

pub(crate) async fn delete(
    state: &PluginState,
    caller: &Caller,
    id: JobId,
) -> Result<(), QueueError> {
    let pool = state.db.pool();
    let owner = caller.user().as_uuid();
    if store::delete_ended_job(pool, id, owner).await? {
        return Ok(());
    }
    match store::tracked_job(pool, id, owner).await? {
        Some(_) => Err(QueueError::WrongState(
            "This job is still queued or running. Stop it first, then delete it.",
        )),
        None => Err(QueueError::NotFound),
    }
}

pub(crate) async fn stop(
    state: &PluginState,
    desk: &Experiments,
    caller: &Caller,
    id: JobId,
) -> Result<(), QueueError> {
    let job = store::tracked_job(state.db.pool(), id, caller.user().as_uuid())
        .await?
        .ok_or(QueueError::NotFound)?;
    if !job.state.is_live() {
        return Err(QueueError::WrongState(
            "This job has already ended, so there is nothing to stop.",
        ));
    }
    if job.admitted {
        let (namespace, name) = workload_of(&job)?;
        within(desk.compute.delete_workload(&namespace, &name, STOP_GRACE)).await?;
    }
    let change = Change {
        state: JobState::Stopped,
        outcome: Some("Stopped by you. Resume it to continue from its last checkpoint.".to_owned()),
    };
    store::transition(state.db.pool(), id, job.state, &change, state.clock.now()).await?;
    Ok(())
}

pub(crate) async fn resume(
    state: &PluginState,
    desk: &Experiments,
    caller: &Caller,
    id: JobId,
) -> Result<(), QueueError> {
    let settings = &desk.settings;
    let owner = caller.user();
    let pool = state.db.pool();
    let job = store::tracked_job(pool, id, owner.as_uuid())
        .await?
        .ok_or(QueueError::NotFound)?;
    if !job.state.may_resume() {
        return Err(QueueError::WrongState(
            "Only a stopped or failed job can be resumed. This one is still queued, running or finished.",
        ));
    }
    let (image, gpu_shares, max_run_hours) = checked_job(settings, &job)?;
    let now = state.clock.now();
    let windows = store::approved_windows(pool, owner.as_uuid(), now).await?;
    domain::admit(
        gpu_shares,
        hours(max_run_hours),
        &windows,
        now,
        settings.offset,
    )?;
    domain::require_gpu_time(
        gpu_shares,
        max_run_hours,
        desk.bookings.gpu_minutes_left(owner.as_uuid()).await?,
    )?;
    let attempt = job
        .attempt
        .checked_add(1)
        .ok_or_else(|| QueueError::Invalid("This job has been resumed too many times.".into()))?;
    let mounts = dataset_mounts(desk, owner, &job.datasets).await?;
    let workload = spec::workload(
        &Experiment {
            id,
            attempt,
            owner,
            image,
            command: &job.command,
            gpu_shares,
            max_run_hours,
            checkpoint_dir: &job.checkpoint_dir,
            datasets: &mounts,
        },
        settings,
    )
    .map_err(QueueError::Spec)?;
    match store::requeue(pool, &job, &spec::manifest(&workload), now).await {
        Ok(true) => {}
        Ok(false) => {
            return Err(QueueError::WrongState(
                "This job changed while it was being resumed. Reload the page and try again.",
            ));
        }
        Err(error) if store::is_folder_in_use(&error) => {
            return Err(Refusal::FolderBusy {
                folder: job.checkpoint_dir,
            }
            .into());
        }
        Err(error) => return Err(error.into()),
    }
    admission::run(state, desk).await?;
    Ok(())
}

fn chosen_datasets(requested: &[String]) -> Result<Vec<String>, QueueError> {
    let mut chosen: Vec<String> = Vec::new();
    for slug in requested {
        let slug = slug.trim();
        if DatasetSlug::new(slug).is_err() {
            return Err(QueueError::Invalid(format!(
                "{slug} is not a dataset name. Copy the short name shown on the Datasets page, such as quiz-marks."
            )));
        }
        if !chosen.iter().any(|known| known == slug) {
            chosen.push(slug.to_owned());
        }
    }
    if chosen.len() > MAX_DATASETS {
        return Err(QueueError::Invalid(format!(
            "Attach at most {MAX_DATASETS} datasets to one job."
        )));
    }
    Ok(chosen)
}

pub(crate) async fn dataset_mounts(
    desk: &Experiments,
    owner: UserId,
    slugs: &[String],
) -> Result<Vec<ClaimMount>, QueueError> {
    if slugs.is_empty() {
        return Ok(Vec::new());
    }
    let claim = desk.library.claim().ok_or_else(|| {
        QueueError::Invalid(
            "Datasets cannot be attached to jobs yet because the studio keeps them only on its own disk. Ask the studio admin to set the dataset claim."
                .to_owned(),
        )
    })?;
    let claim = ClaimName::new(claim).map_err(QueueError::Spec)?;
    let slugs = slugs
        .iter()
        .map(|slug| DatasetSlug::new(slug.clone()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(QueueError::Spec)?;
    let mounted = tokio::time::timeout(
        OUTBOUND_TIMEOUT,
        desk.library
            .attachable(PersonId::from_uuid(owner.as_uuid()), &slugs),
    )
    .await
    .map_err(|_| QueueError::Timeout)?
    .map_err(|error| match error {
        DatasetError::NotVisible(_) => QueueError::Invalid(capitalised(&error.to_string())),
        DatasetError::Unavailable(reason) => QueueError::Library(reason),
        DatasetError::NotReady(_) => QueueError::NotReady(capitalised(&error.to_string())),
    })?;
    Ok(mounted
        .into_iter()
        .map(|dataset| ClaimMount {
            claim: claim.clone(),
            mount_path: format!("{DATASET_ROOT}/{}", dataset.slug),
            sub_path: Some(dataset.folder),
            read_only: true,
        })
        .collect())
}

fn capitalised(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect::<String>() + "."
    })
}

pub(crate) fn checked_job<'a>(
    settings: &'a Settings,
    job: &TrackedJob,
) -> Result<(&'a ImageRef, NonZeroU32, NonZeroU32), QueueError> {
    let image = settings.image(&job.image).ok_or_else(|| {
        QueueError::Invalid(format!(
            "{} is no longer an allowed container image. Submit the job again with one from the list.",
            job.image
        ))
    })?;
    Ok((
        image,
        shares(settings, positive(job.gpu_shares)?)?,
        run_hours(settings, positive(job.max_run_hours)?)?,
    ))
}

pub(crate) async fn observe_reporting(
    state: &PluginState,
    desk: &Experiments,
    job: &TrackedJob,
) -> Result<bool, QueueError> {
    match observe(state, desk, job).await {
        Ok(()) => Ok(true),
        Err(error) if error.is_upstream() => {
            tracing::warn!(job = %job.id, %error, "the live state of a queued job could not be read");
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

async fn observe(
    state: &PluginState,
    desk: &Experiments,
    job: &TrackedJob,
) -> Result<(), QueueError> {
    let (namespace, name) = workload_of(job)?;
    let workload = within(desk.compute.workload(&namespace, &name)).await?;
    if let Some(change) = domain::observe(job.state, workload.as_ref().map(|found| &found.phase)) {
        store::transition(
            state.db.pool(),
            job.id,
            job.state,
            &change,
            state.clock.now(),
        )
        .await?;
    }
    Ok(())
}

pub(crate) async fn free_shares(desk: &Experiments) -> Result<u32, QueueError> {
    let reading = within(
        desk.compute
            .gpu_nodes(std::slice::from_ref(&desk.settings.namespace)),
    )
    .await?;
    for entry in &reading.unread {
        tracing::warn!(namespace = %entry.namespace, reason = %entry.reason, "GPU use in a namespace could not be read while counting free shares");
    }
    Ok(reading
        .nodes
        .iter()
        .filter(|node| node.schedulable)
        .flat_map(|node| &node.gpus)
        .filter(|gpu| gpu.resource == desk.settings.gpu_resource)
        .map(|gpu| gpu.allocatable.saturating_sub(gpu.in_use))
        .fold(0, u32::saturating_add))
}

pub(crate) async fn remove_workload(
    desk: &Experiments,
    namespace: &Namespace,
    name: &WorkloadName,
) {
    if let Err(error) = within(desk.compute.delete_workload(namespace, name, STOP_GRACE)).await {
        tracing::warn!(%namespace, %name, %error, "a queued job could not be removed after its record changed");
    }
}

fn workload_of(job: &TrackedJob) -> Result<(Namespace, WorkloadName), QueueError> {
    Ok((
        Namespace::new(job.namespace.clone()).map_err(QueueError::Spec)?,
        job.id
            .workload_name(job.attempt)
            .map_err(QueueError::Spec)?,
    ))
}

fn check_command(command: &[String]) -> Result<(), QueueError> {
    let length: usize = command.iter().map(String::len).sum();
    if command.is_empty() || command.iter().any(String::is_empty) || length > MAX_COMMAND_CHARS {
        return Err(QueueError::Invalid(format!(
            "Give the command that starts training, such as python train.py --epochs 10, in at most {MAX_COMMAND_CHARS} characters."
        )));
    }
    Ok(())
}

fn check_folder(folder: &str) -> Result<(), QueueError> {
    let well_formed = folder
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && folder.len() <= MAX_FOLDER_CHARS
        && folder
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if well_formed {
        Ok(())
    } else {
        Err(QueueError::Invalid(format!(
            "Name the checkpoint folder with 1 to {MAX_FOLDER_CHARS} lowercase letters, digits, '-' or '_', such as resnet-baseline."
        )))
    }
}

fn shares(settings: &Settings, requested: u32) -> Result<NonZeroU32, QueueError> {
    NonZeroU32::new(requested)
        .filter(|shares| *shares <= settings.pool_shares)
        .ok_or_else(|| {
            QueueError::Invalid(format!("Ask for 1 to {} GPU shares.", settings.pool_shares))
        })
}

fn run_hours(settings: &Settings, requested: u32) -> Result<NonZeroU32, QueueError> {
    NonZeroU32::new(requested)
        .filter(|hours| *hours <= settings.max_run_hours)
        .ok_or_else(|| {
            QueueError::Invalid(format!(
                "Set a time limit of 1 to {} hours.",
                settings.max_run_hours
            ))
        })
}

pub(crate) fn hours(count: NonZeroU32) -> time::Duration {
    time::Duration::hours(i64::from(count.get()))
}

fn positive(value: i32) -> Result<u32, QueueError> {
    u32::try_from(value)
        .map_err(|_| QueueError::Invalid(format!("{value} is not a positive number")))
}

pub(crate) fn column_integer(value: u32) -> Result<i32, QueueError> {
    i32::try_from(value)
        .map_err(|_| QueueError::Invalid(format!("{value} is larger than a job can record")))
}

pub(crate) async fn within<T, E: Into<QueueError>>(
    call: impl Future<Output = Result<T, E>>,
) -> Result<T, QueueError> {
    tokio::time::timeout(OUTBOUND_TIMEOUT, call)
        .await
        .map_err(|_| QueueError::Timeout)?
        .map_err(Into::into)
}
