use std::num::NonZeroU32;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::events::NotebookStopped;
use studio_plugin::{Caller, PluginState, Problem, UserId};
use studio_ports::datasets::MountedDataset;
use studio_ports::notebooks::{ServerSpec, ServerState};
use studio_ports::roster::PersonId;
use url::form_urlencoded::byte_serialize;
use uuid::Uuid;

use crate::error::NotebookError;
use crate::hub::{Hub, hub_name};
use crate::lite::{file_names, is_installed, is_notebook, served};
use crate::runtime::{self, Choice, Facts, LabAllows, RuntimeOffer, STUDENT_GPU_MINUTES};
use crate::seat;
use crate::sections::{self, Section};
use crate::shelf::{ClassGpu, LabNotebook, RunsOn};
use crate::versions;
use crate::{Shared, lab_folder};

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Browser,
    Server,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    Stopped,
    Starting,
    Running,
}

#[derive(Serialize)]
pub struct NotebookPage {
    title: String,
    runs_in: Place,
    server: Option<ServerStatus>,
    browser_ready: bool,
    address: String,
    notebook_file: Option<String>,
    grading_assignment: Option<Uuid>,
    datasets_too_large: bool,
    runtime: RuntimeOffer,
    objective: Option<String>,
    steps: Vec<String>,
    sections: Vec<Section>,
    starter_notebook: Option<serde_json::Value>,
    gpu_follows_turns: bool,
}

#[derive(Deserialize)]
struct Leaving {
    notebook: Option<String>,
}

#[derive(Deserialize)]
struct Starting {
    runtime: Option<Choice>,
    gpu_gb: Option<u16>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visit {
    Look,
    Start(Option<(Choice, Option<u16>)>),
}

pub(crate) async fn page(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
) -> Result<Json<NotebookPage>, Problem> {
    Ok(Json(
        open(&shared, &state, &caller, lab, Visit::Look).await?,
    ))
}

pub(crate) async fn start(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
    body: Bytes,
) -> Result<Json<NotebookPage>, Problem> {
    let choice = serde_json::from_slice::<Starting>(&body)
        .ok()
        .and_then(|starting| starting.runtime.map(|choice| (choice, starting.gpu_gb)));
    Ok(Json(
        open(&shared, &state, &caller, lab, Visit::Start(choice)).await?,
    ))
}

pub(crate) async fn stop(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    let notebook = shared
        .notebook_of(caller.user().as_uuid(), lab, state.clock.now())
        .await?;
    let sent = serde_json::from_slice::<Leaving>(&body)
        .ok()
        .and_then(|leaving| leaving.notebook);
    versions::keep_at_session_end(&shared, &state, &caller, lab, &notebook, sent).await;
    if let (RunsOn::Server { .. } | RunsOn::Either { .. }, Some(hub)) =
        (notebook.runs_on, shared.hub.as_ref())
    {
        let user = hub_name(caller.user()).map_err(NotebookError::from)?;
        hub.stop(&user).await.map_err(NotebookError::from)?;
        gpu_stopped(&state, caller.user()).await;
    }
    stopped(&state, &caller, &notebook);
    Ok(StatusCode::NO_CONTENT)
}

fn stopped(state: &PluginState, caller: &Caller, notebook: &LabNotebook) {
    state.publish(&NotebookStopped {
        user: caller.user(),
        lab: notebook.code.as_str().to_owned(),
    });
}

async fn open(
    shared: &Shared,
    state: &PluginState,
    caller: &Caller,
    lab: Uuid,
    visit: Visit,
) -> Result<NotebookPage, NotebookError> {
    let now = state.clock.now();
    let notebook = shared.notebook_for(caller, lab, now).await?;
    let offer = offer(shared, state, caller, lab, &notebook).await?;
    let sections = bind_sections(shared, state, caller, lab).await?;
    let picked = pick(shared, state, caller, lab, &offer, visit).await?;
    let server = match (notebook.runs_on, shared.hub.as_ref()) {
        (RunsOn::Server { memory_mib }, Some(hub)) => Some(match visit {
            Visit::Start(_) => {
                start_server(
                    shared,
                    state,
                    caller,
                    hub,
                    lab,
                    &notebook,
                    (memory_mib, None),
                )
                .await?
            }
            Visit::Look => hub.state(&hub_name(caller.user())?).await?,
        }),
        (RunsOn::Either { memory_mib }, Some(hub)) => match (visit, picked) {
            (Visit::Start(_), Some((Choice::Gpu | Choice::CpuServer, gpu_gb))) => Some(
                start_server(
                    shared,
                    state,
                    caller,
                    hub,
                    lab,
                    &notebook,
                    (memory_mib, gpu_gb),
                )
                .await?,
            ),
            (Visit::Start(_), _) => {
                let user = hub_name(caller.user())?;
                if hub.state(&user).await? != ServerState::Stopped {
                    hub.stop(&user).await?;
                }
                gpu_stopped(state, caller.user()).await;
                None
            }
            (Visit::Look, _) => match hub.state(&hub_name(caller.user())?).await? {
                ServerState::Stopped => {
                    gpu_stopped(state, caller.user()).await;
                    None
                }
                running => Some(running),
            },
        },
        _ => None,
    };
    if server == Some(ServerState::Stopped) {
        stopped(state, caller, &notebook);
        gpu_stopped(state, caller.user()).await;
    }
    let notebook_file = match shared.notebook_file(&notebook).await {
        Ok(name) => Some(name),
        Err(NotebookError::NoNotebookFile) => None,
        Err(error) => return Err(error),
    };
    let datasets_too_large =
        server.is_none() && served(shared, state, caller, &notebook).await.too_large;
    let address = match (server, shared.hub.as_ref()) {
        (Some(_), Some(hub)) => server_address(hub, caller, &notebook)?,
        _ => browser_address(shared, lab, &notebook).await?,
    };
    let starter_notebook =
        (!sections.is_empty()).then(|| sections::skeleton(&notebook.title, &sections));
    Ok(NotebookPage {
        title: notebook.title,
        runs_in: if server.is_some() {
            Place::Server
        } else {
            Place::Browser
        },
        server: server.map(|state| match state {
            ServerState::Stopped => ServerStatus::Stopped,
            ServerState::Starting => ServerStatus::Starting,
            ServerState::Running => ServerStatus::Running,
        }),
        browser_ready: is_installed(&shared.browser).await,
        address,
        notebook_file,
        grading_assignment: notebook.grading_assignment,
        datasets_too_large,
        runtime: offer,
        starter_notebook,
        objective: notebook.brief.objective,
        steps: notebook.brief.steps,
        sections,
        gpu_follows_turns: shared.turns_required(),
    })
}

async fn pick(
    shared: &Shared,
    state: &PluginState,
    caller: &Caller,
    lab: Uuid,
    offer: &RuntimeOffer,
    visit: Visit,
) -> Result<Option<(Choice, Option<u16>)>, NotebookError> {
    let now = state.clock.now();
    if shared.turns_required() && matches!(visit, Visit::Start(_)) {
        seat::may_edit(shared, state, caller, lab, now).await?;
    }
    Ok(match visit {
        Visit::Start(Some((Choice::Gpu, _))) if shared.turns_required() => Some((
            Choice::Gpu,
            Some(seat::may_run_gpu(shared, caller, lab, now).await?),
        )),
        Visit::Start(Some((kind, gpu_gb))) => Some((
            kind,
            offer
                .pick(kind, gpu_gb)
                .map_err(NotebookError::MachineClosed)?,
        )),
        _ => None,
    })
}

async fn bind_sections(
    shared: &Shared,
    state: &PluginState,
    caller: &Caller,
    lab: Uuid,
) -> Result<Vec<Section>, NotebookError> {
    let person = PersonId::from_uuid(caller.user().as_uuid());
    let batches: Vec<Uuid> = shared
        .roster
        .batches_of(person)
        .await?
        .iter()
        .map(|batch| batch.as_uuid())
        .collect();
    let now = state.clock.now();
    let Some(plan) = shared.shelf.lab_plan(lab, &batches, now).await? else {
        sections::store::unbind(state.db.pool(), caller.user().as_uuid(), lab).await?;
        return Ok(Vec::new());
    };
    let found = sections::sections_of(&plan);
    sections::store::bind(
        state.db.pool(),
        caller.user().as_uuid(),
        lab,
        &plan,
        &found,
        now,
    )
    .await?;
    Ok(found)
}

pub(crate) async fn start_server(
    shared: &Shared,
    state: &PluginState,
    caller: &Caller,
    hub: &Hub,
    lab: Uuid,
    notebook: &LabNotebook,
    (memory_mib, gpu_gb): (NonZeroU32, Option<u16>),
) -> Result<ServerState, NotebookError> {
    let spec = ServerSpec {
        bundle: Some(notebook.files.clone()),
        memory_mib,
        gpu_gb,
        datasets: mounted_datasets(shared, caller).await,
        execution_timeout_seconds: seat::timeout(state),
    };
    let started = hub.start(&hub_name(caller.user())?, &spec).await?;
    if gpu_gb.is_some()
        && let Err(error) = crate::reaper::keep_reaping(
            state.db.pool(),
            crate::reaper::next_minute(state.clock.now()),
        )
        .await
    {
        tracing::warn!(%error, "the GPU reaper could not be scheduled");
    }
    if gpu_gb.is_some()
        && let Err(error) =
            runtime::started(state.db.pool(), caller.user(), lab, state.clock.now()).await
    {
        tracing::warn!(%error, "a GPU notebook started without its minutes being recorded");
    }
    Ok(started)
}

pub(crate) async fn stop_for_disabled(
    shared: &Shared,
    state: &PluginState,
    user: UserId,
) -> Result<(), NotebookError> {
    let stopped = match shared.hub.as_ref() {
        Some(hub) => hub
            .stop(&hub_name(user)?)
            .await
            .map_err(NotebookError::from),
        None => Ok(()),
    };
    gpu_stopped(state, user).await;
    stopped
}

async fn gpu_stopped(state: &PluginState, user: UserId) {
    if let Err(error) = runtime::stopped(state.db.pool(), user, state.clock.now()).await {
        tracing::warn!(%error, "the end of a GPU notebook could not be recorded");
    }
}

async fn offer(
    shared: &Shared,
    state: &PluginState,
    caller: &Caller,
    lab: Uuid,
    notebook: &LabNotebook,
) -> Result<RuntimeOffer, NotebookError> {
    let now = state.clock.now();
    let lab_allows = LabAllows::of(notebook.runs_on);
    let minutes_per_day = u32::try_from(state.policy().number(&STUDENT_GPU_MINUTES)).unwrap_or(0);
    let memory_mib = match notebook.runs_on {
        RunsOn::Browser => None,
        RunsOn::Server { memory_mib } | RunsOn::Either { memory_mib } => Some(memory_mib),
    };
    if lab_allows == LabAllows::Browser {
        return Ok(RuntimeOffer::new(
            lab_allows,
            &Facts {
                hub: shared.hub.is_some(),
                own_lab: false,
                minutes_left: minutes_per_day,
                minutes_per_day,
                memory_mib,
                gpu: ClassGpu::default(),
            },
        ));
    }
    let used = runtime::minutes_used_today(state.db.pool(), caller.user(), now).await?;
    Ok(RuntimeOffer::new(
        lab_allows,
        &Facts {
            hub: shared.hub.is_some(),
            own_lab: takes_lab(shared, caller, lab).await?,
            minutes_left: minutes_per_day.saturating_sub(used),
            minutes_per_day,
            memory_mib,
            gpu: shared.shelf.class_gpu(now).await?,
        },
    ))
}

async fn takes_lab(shared: &Shared, caller: &Caller, lab: Uuid) -> Result<bool, NotebookError> {
    let taking = shared.shelf.batches_taking(lab).await?;
    if taking.is_empty() {
        return Ok(false);
    }
    let person = PersonId::from_uuid(caller.user().as_uuid());
    Ok(shared
        .roster
        .batches_of(person)
        .await?
        .iter()
        .any(|batch| taking.contains(&batch.as_uuid())))
}

async fn mounted_datasets(shared: &Shared, caller: &Caller) -> Vec<MountedDataset> {
    let person = PersonId::from_uuid(caller.user().as_uuid());
    match shared.datasets.notebook_datasets(person).await {
        Ok(datasets) => datasets,
        Err(error) => {
            tracing::warn!(%error, "the notebook starts without library datasets");
            Vec::new()
        }
    }
}

fn server_address(
    hub: &Hub,
    caller: &Caller,
    notebook: &LabNotebook,
) -> Result<String, NotebookError> {
    let folder = lab_folder(notebook);
    let path = format!(
        "jupyter/user/{}/lab/tree/{folder}",
        hub_name(caller.user())?
    );
    Ok(hub
        .origin
        .join(&path)
        .map_err(|error| NotebookError::Upstream(error.to_string()))?
        .into())
}

async fn browser_address(
    shared: &Shared,
    lab: Uuid,
    notebook: &LabNotebook,
) -> Result<String, NotebookError> {
    let names = file_names(shared.files.as_ref(), &notebook.files).await?;
    let opening = names.iter().find(|name| is_notebook(name)).map(|name| {
        format!(
            "?notebook={}",
            byte_serialize(name.as_bytes()).collect::<String>()
        )
    });
    Ok(format!(
        "/api/notebooks/lite/{lab}/lab/index.html{}",
        opening.unwrap_or_default()
    ))
}
