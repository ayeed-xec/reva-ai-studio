use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::events::NotebookStopped;
use studio_plugin::{Caller, PluginState, Problem};
use studio_ports::datasets::MountedDataset;
use studio_ports::notebooks::{ServerSpec, ServerState};
use studio_ports::roster::PersonId;
use url::form_urlencoded::byte_serialize;
use uuid::Uuid;

use crate::error::NotebookError;
use crate::hub::{Hub, hub_name};
use crate::lite::{file_names, is_installed, is_notebook, served};
use crate::shelf::{LabNotebook, RunsOn};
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
}

#[derive(Deserialize)]
struct Leaving {
    notebook: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visit {
    Look,
    Start,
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
) -> Result<Json<NotebookPage>, Problem> {
    Ok(Json(
        open(&shared, &state, &caller, lab, Visit::Start).await?,
    ))
}

pub(crate) async fn stop(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    let notebook = shared.notebook(lab, state.clock.now()).await?;
    let sent = serde_json::from_slice::<Leaving>(&body)
        .ok()
        .and_then(|leaving| leaving.notebook);
    versions::keep_at_session_end(&shared, &state, &caller, lab, &notebook, sent).await;
    if let (RunsOn::Server { .. }, Some(hub)) = (notebook.runs_on, shared.hub.as_ref()) {
        let user = hub_name(caller.user()).map_err(NotebookError::from)?;
        hub.stop(&user).await.map_err(NotebookError::from)?;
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
    let notebook = shared.notebook(lab, state.clock.now()).await?;
    let server = match (notebook.runs_on, shared.hub.as_ref()) {
        (RunsOn::Server { memory_mib }, Some(hub)) => {
            let user = hub_name(caller.user())?;
            Some(if visit == Visit::Start {
                let spec = ServerSpec {
                    bundle: Some(notebook.files.clone()),
                    memory_mib,
                    datasets: mounted_datasets(shared, caller).await,
                };
                hub.start(&user, &spec).await?
            } else {
                hub.state(&user).await?
            })
        }
        _ => None,
    };
    if server == Some(ServerState::Stopped) {
        stopped(state, caller, &notebook);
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
    })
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
            "?path={}",
            byte_serialize(name.as_bytes()).collect::<String>()
        )
    });
    Ok(format!(
        "/api/notebooks/lite/{lab}/lab/index.html{}",
        opening.unwrap_or_default()
    ))
}
