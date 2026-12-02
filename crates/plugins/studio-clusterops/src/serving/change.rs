use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use studio_cluster::kubernetes::{ClusterError, Kind, ObjectRef, Removal};
use studio_plugin::{Caller, PluginState};
use time::OffsetDateTime;
use uuid::Uuid;

use super::store::{self, ChangeRow};
use super::{ChangeSeed, Scene, engine};
use crate::HIGH_RISK;
use crate::actions::{Outcome, Refusal, Risk};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::service::{Names, Person};
use crate::store::{self as history, ActionRow};

const CACHE_SERVERS: Kind =
    Kind::custom("production-stack.vllm.ai", "v1alpha1", "cacheservers", true);
const CACHE_WORKERS: &str = "maxGpuWorkers";
const LOST_GPU: &str = "No GPU context found";
const CACHE_LOG_LINES: u32 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "clusterops_serving_change", rename_all = "snake_case")]
pub(crate) enum ChangeKind {
    SwitchModel,
    ChangeSettings,
    AddEngine,
    RemoveEngine,
}

#[derive(Clone, Copy)]
enum Wait {
    Nothing,
    EngineGone,
    EngineSettled,
    CacheReady,
    OthersReady,
    RouterReady,
}

#[derive(Clone, Copy)]
enum Act {
    StopEngine,
    RestartCache,
    LoadSettings,
    RecreateEngine,
    CreateEngine,
    DeleteEngine,
    RestartOtherEngines,
    RestartRouter,
    Check,
}

const SWITCH: [(Wait, Act); 6] = [
    (Wait::Nothing, Act::StopEngine),
    (Wait::EngineGone, Act::RestartCache),
    (Wait::CacheReady, Act::LoadSettings),
    (Wait::Nothing, Act::RecreateEngine),
    (Wait::EngineSettled, Act::RestartRouter),
    (Wait::RouterReady, Act::Check),
];

const SETTINGS: [(Wait, Act); 4] = [
    (Wait::Nothing, Act::LoadSettings),
    (Wait::Nothing, Act::RecreateEngine),
    (Wait::EngineSettled, Act::RestartRouter),
    (Wait::RouterReady, Act::Check),
];

const ADD: [(Wait, Act); 5] = [
    (Wait::Nothing, Act::CreateEngine),
    (Wait::EngineSettled, Act::RestartCache),
    (Wait::CacheReady, Act::RestartOtherEngines),
    (Wait::OthersReady, Act::RestartRouter),
    (Wait::RouterReady, Act::Check),
];

const REMOVE: [(Wait, Act); 5] = [
    (Wait::Nothing, Act::DeleteEngine),
    (Wait::EngineGone, Act::RestartCache),
    (Wait::CacheReady, Act::RestartOtherEngines),
    (Wait::OthersReady, Act::RestartRouter),
    (Wait::RouterReady, Act::Check),
];

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Move {
    Continue,
    RollBack,
    Close,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum ChangeState {
    Running,
    Stopped,
    Finished,
    Closed,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum StepState {
    Done,
    Current,
    Stopped,
    ToDo,
}

#[derive(Debug, Serialize)]
struct StepView {
    title: &'static str,
    state: StepState,
}

#[derive(Debug, Serialize)]
pub(crate) struct ChangeView {
    id: Uuid,
    kind: ChangeKind,
    tier: String,
    engine: String,
    reason: String,
    rolled_back: bool,
    state: ChangeState,
    steps: Vec<StepView>,
    note: String,
    waiting: bool,
    started_by: Person,
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    last_by: Person,
    #[serde(with = "time::serde::rfc3339")]
    last_at: OffsetDateTime,
}

enum Ran {
    Waiting(String),
    Done(String),
    Failed(String),
}

impl ChangeKind {
    fn steps(self) -> &'static [(Wait, Act)] {
        match self {
            Self::SwitchModel => &SWITCH,
            Self::ChangeSettings => &SETTINGS,
            Self::AddEngine => &ADD,
            Self::RemoveEngine => &REMOVE,
        }
    }

    pub(crate) fn step_titles(self) -> Vec<&'static str> {
        self.steps().iter().map(|&(_, act)| act.title()).collect()
    }

    fn step_count(self) -> i16 {
        i16::try_from(self.steps().len()).unwrap_or(i16::MAX)
    }

    fn name(self) -> &'static str {
        match self {
            Self::SwitchModel => "switch_model",
            Self::ChangeSettings => "change_engine_settings",
            Self::AddEngine => "add_engine",
            Self::RemoveEngine => "remove_engine",
        }
    }

    fn inverse(self) -> Self {
        match self {
            Self::SwitchModel | Self::ChangeSettings => self,
            Self::AddEngine => Self::RemoveEngine,
            Self::RemoveEngine => Self::AddEngine,
        }
    }
}

impl Act {
    fn title(self) -> &'static str {
        match self {
            Self::StopEngine => "Stop the engine",
            Self::RestartCache => "Restart the cache server to free GPU memory",
            Self::LoadSettings => "Give the engine its new settings",
            Self::RecreateEngine => "Recreate the engine so it starts with them",
            Self::CreateEngine => "Create the new engine",
            Self::DeleteEngine => "Delete the engine",
            Self::RestartOtherEngines => "Restart the tier's other engines so they reconnect",
            Self::RestartRouter => "Restart the router so it finds the engines",
            Self::Check => "Check that the tier answers",
        }
    }
}

impl ChangeRow {
    fn finished(&self) -> bool {
        self.steps_done >= self.step_count
    }

    fn current(&self) -> Option<(Wait, Act)> {
        usize::try_from(self.steps_done)
            .ok()
            .and_then(|done| self.kind.steps().get(done).copied())
    }
}

pub(crate) async fn begin(
    connection: &mut PgConnection,
    seed: &ChangeSeed,
    summary: &str,
    by: Uuid,
    reason: &str,
    now: OffsetDateTime,
) -> Result<(Outcome, String), ConsoleFailure> {
    if store::open_change(&mut *connection, &seed.tier)
        .await?
        .is_some()
    {
        return Err(Refusal::InUse(format!(
            "The {} tier already has a serving change in progress. Finish it, roll it back or close it on the Model serving page first.",
            seed.tier
        ))
        .into());
    }
    let steps = seed.kind.step_count();
    store::insert_change(
        &mut *connection,
        &ChangeRow {
            id: Uuid::now_v7(),
            kind: seed.kind,
            tier: seed.tier.clone(),
            engine: seed.engine.clone(),
            wanted: seed.wanted.clone(),
            previous: seed.previous.clone(),
            reason: reason.trim().to_owned(),
            steps_done: 0,
            step_count: steps,
            stopped: None,
            rolled_back: false,
            started_by: by,
            updated_by: by,
            created_at: now,
            updated_at: now,
        },
    )
    .await?;
    Ok((
        Outcome::Done,
        format!(
            "Started: {summary}, in {steps} steps. The Model serving page runs them in order and shows where it is."
        ),
    ))
}

pub(crate) async fn advance(
    state: &PluginState,
    console: &Console,
    caller: &Caller,
    id: Uuid,
    request: Move,
) -> Result<ChangeView, ConsoleFailure> {
    if !caller.holds(HIGH_RISK) {
        return Err(Refusal::HighRiskNotAllowed.into());
    }
    let mut transaction = state.db.pool().begin().await?;
    if !history::take_cluster_lock(&mut transaction).await? {
        return Err(Refusal::Busy.into());
    }
    let mut row = store::change_for_update(&mut *transaction, id)
        .await?
        .ok_or_else(|| {
            ConsoleFailure::Missing(
                "This serving change does not exist. Reload the Model serving page.".to_owned(),
            )
        })?;
    if row.finished() {
        return Err(Refusal::NothingToChange(
            "This serving change is already finished. Reload the Model serving page.".to_owned(),
        )
        .into());
    }
    let now = state.clock.now();
    let by = caller.user().as_uuid();
    let step = row.steps_done;
    let (outcome, detail) = match request {
        Move::Continue => match run(console, &row).await? {
            Ran::Waiting(note) => {
                let names = Names::load(state).await?;
                return Ok(view(row, &names, Some(note)));
            }
            Ran::Done(detail) => {
                row.steps_done = row.steps_done.saturating_add(1);
                row.stopped = None;
                (Outcome::Done, detail)
            }
            Ran::Failed(error) => {
                row.stopped = Some(stopped_note(&row, &error));
                (Outcome::Failed, error)
            }
        },
        Move::RollBack => {
            roll_back(&mut row);
            (
                Outcome::Done,
                "Rolled back: the steps start again from the first one, this time with the earlier settings."
                    .to_owned(),
            )
        }
        Move::Close => {
            row.stopped = Some(format!(
                "Closed at step {} of {} before it finished. Check the tier on this page; the cluster may be half changed.",
                row.steps_done.saturating_add(1),
                row.step_count
            ));
            row.steps_done = row.step_count;
            (Outcome::Done, "Closed without finishing.".to_owned())
        }
    };
    row.updated_by = by;
    row.updated_at = now;
    store::save_change(&mut *transaction, &row).await?;
    history::record_action(
        &mut *transaction,
        &ActionRow {
            id: Uuid::now_v7(),
            actor: by,
            kind: row.kind.name().to_owned(),
            target: row.engine.clone(),
            reason: row.reason.clone(),
            risk: Risk::High,
            before: json!({ "step": step.saturating_add(1) }),
            after: json!({ "steps_done": row.steps_done, "step_count": row.step_count }),
            outcome,
            detail,
            created_at: now,
        },
    )
    .await?;
    transaction.commit().await?;
    let names = Names::load(state).await?;
    Ok(view(row, &names, None))
}

pub(crate) async fn recent(state: &PluginState) -> Result<Vec<ChangeView>, ConsoleFailure> {
    let rows = store::recent_changes(state.db.pool()).await?;
    let names = Names::load(state).await?;
    Ok(rows
        .into_iter()
        .map(|row| view(row, &names, None))
        .collect())
}

fn roll_back(row: &mut ChangeRow) {
    row.kind = row.kind.inverse();
    std::mem::swap(&mut row.wanted, &mut row.previous);
    row.steps_done = 0;
    row.step_count = row.kind.step_count();
    row.stopped = None;
    row.rolled_back = !row.rolled_back;
}

async fn run(console: &Console, row: &ChangeRow) -> Result<Ran, ConsoleFailure> {
    let Some((wait, act)) = row.current() else {
        return Ok(Ran::Done("Nothing is left to do.".to_owned()));
    };
    let scene = Scene::look(console).await?;
    if let Some(note) = pending(wait, &scene, row) {
        return Ok(Ran::Waiting(format!(
            "Step {} of {}: {note}",
            row.steps_done.saturating_add(1),
            row.step_count
        )));
    }
    Ok(match perform(act, console, &scene, row).await {
        Ok(detail) => Ran::Done(detail),
        Err(error) => Ran::Failed(error),
    })
}

fn pending(wait: Wait, scene: &Scene, row: &ChangeRow) -> Option<String> {
    let engine = row.engine.as_str();
    let router = format!("{}-router", row.tier);
    let cache = format!("{}-cache", row.tier);
    let gone =
        || (!scene.running(engine).is_empty()).then(|| format!("Waiting for {engine} to stop."));
    match wait {
        Wait::Nothing => None,
        Wait::EngineGone => gone(),
        Wait::EngineSettled => match scene.runtime(engine).map(engine::replicas) {
            Some(0) | None => gone(),
            Some(_) => (!scene.ready(engine)).then(|| {
                format!("Waiting for {engine} to load its model. This takes 2-10 minutes.")
            }),
        },
        Wait::CacheReady => (!scene.ready(&cache))
            .then(|| format!("Waiting for the cache server {cache} to start again.")),
        Wait::OthersReady => {
            let waiting: Vec<&str> = scene
                .engines(&row.tier)
                .into_iter()
                .filter(|runtime| engine::name(runtime) != engine && engine::replicas(runtime) > 0)
                .map(engine::name)
                .filter(|name| !scene.ready(name))
                .collect();
            (!waiting.is_empty())
                .then(|| format!("Waiting for {} to start again.", waiting.join(", ")))
        }
        Wait::RouterReady => (!scene.ready(&router))
            .then(|| format!("Waiting for the router {router} to start again.")),
    }
}

async fn perform(
    act: Act,
    console: &Console,
    scene: &Scene,
    row: &ChangeRow,
) -> Result<String, String> {
    let namespace = console.serving.namespace.as_str();
    let engine = row.engine.as_str();
    let object = |kind| ObjectRef {
        kind,
        namespace: Some(namespace),
        name: engine,
    };
    let said = |error: ClusterError| error.to_string();
    match act {
        Act::StopEngine => {
            let stop = json!({ "spec": { "deploymentConfig": { "replicas": 0 } } });
            console
                .cluster
                .patch(object(Kind::VLLM_RUNTIMES), &stop)
                .await
                .map_err(said)?;
            Ok(format!("Asked {engine} to stop."))
        }
        Act::LoadSettings => {
            console
                .cluster
                .patch(object(Kind::VLLM_RUNTIMES), &row.wanted)
                .await
                .map_err(said)?;
            Ok(format!("Gave {engine} its new settings."))
        }
        Act::CreateEngine => {
            console
                .cluster
                .apply(object(Kind::VLLM_RUNTIMES), &row.wanted)
                .await
                .map_err(said)?;
            Ok(format!("Created {engine}."))
        }
        Act::DeleteEngine => {
            console
                .cluster
                .delete(object(Kind::VLLM_RUNTIMES), &Removal::default())
                .await
                .map_err(said)?;
            Ok(format!("Deleted {engine}."))
        }
        Act::RecreateEngine => {
            for kind in [Kind::DEPLOYMENTS, Kind::SERVICES] {
                console
                    .cluster
                    .delete(object(kind), &Removal::default())
                    .await
                    .map_err(said)?;
            }
            Ok(format!(
                "Removed the program and address of {engine}; the serving add-on makes them again."
            ))
        }
        Act::RestartCache => {
            let engines = scene.engines(&row.tier).len();
            set_cache_workers(console, &row.tier, engines)
                .await
                .map_err(said)?;
            restart(
                console,
                scene,
                &format!("{}-cache", row.tier),
                "cache server",
            )
            .await
        }
        Act::RestartOtherEngines => {
            let mut restarted = Vec::new();
            for other in scene.engines(&row.tier) {
                let name = engine::name(other);
                if name != engine {
                    delete_pods(console, scene, name).await.map_err(said)?;
                    restarted.push(name);
                }
            }
            Ok(if restarted.is_empty() {
                "No other engine runs on this tier.".to_owned()
            } else {
                format!("Restarted {}.", restarted.join(", "))
            })
        }
        Act::RestartRouter => {
            restart(console, scene, &format!("{}-router", row.tier), "router").await
        }
        Act::Check => check(console, scene, row).await,
    }
}

async fn restart(
    console: &Console,
    scene: &Scene,
    deployment: &str,
    role: &str,
) -> Result<String, String> {
    let count = delete_pods(console, scene, deployment)
        .await
        .map_err(|error| error.to_string())?;
    if count == 0 {
        return Err(format!(
            "there is no running {role} {deployment}; start it from the Fix a problem page"
        ));
    }
    Ok(format!("Restarted the {role} {deployment}."))
}

async fn delete_pods(
    console: &Console,
    scene: &Scene,
    deployment: &str,
) -> Result<usize, ClusterError> {
    let pods = scene.running(deployment);
    for pod in &pods {
        console
            .cluster
            .delete(
                ObjectRef {
                    kind: Kind::PODS,
                    namespace: Some(&console.serving.namespace),
                    name: &pod.metadata.name,
                },
                &Removal::default(),
            )
            .await?;
    }
    Ok(pods.len())
}

async fn set_cache_workers(
    console: &Console,
    tier: &str,
    engines: usize,
) -> Result<(), ClusterError> {
    let name = format!("{tier}-cache");
    let object = ObjectRef {
        kind: CACHE_SERVERS,
        namespace: Some(&console.serving.namespace),
        name: &name,
    };
    let Some(server) = console.cluster.get::<Value>(object).await? else {
        return Ok(());
    };
    let Some(keys) = locate(&server["spec"], CACHE_WORKERS) else {
        return Ok(());
    };
    let pointer = format!("/{}", keys.join("/"));
    if server["spec"].pointer(&pointer) == Some(&json!(engines)) {
        return Ok(());
    }
    let patch = keys
        .iter()
        .rev()
        .fold(json!(engines), |inner, key| json!({ key.as_str(): inner }));
    console
        .cluster
        .patch(object, &json!({ "spec": patch }))
        .await
        .map(|_| ())
}

fn locate(value: &Value, key: &str) -> Option<Vec<String>> {
    let fields = value.as_object()?;
    if fields.contains_key(key) {
        return Some(vec![key.to_owned()]);
    }
    fields.iter().find_map(|(name, inner)| {
        locate(inner, key).map(|mut path| {
            path.insert(0, name.clone());
            path
        })
    })
}

async fn check(console: &Console, scene: &Scene, row: &ChangeRow) -> Result<String, String> {
    let cache = format!("{}-cache", row.tier);
    if let Some(pod) = scene.running(&cache).first() {
        let log = console
            .cluster
            .logs(
                &console.serving.namespace,
                &pod.metadata.name,
                None,
                CACHE_LOG_LINES,
            )
            .await
            .map_err(|error| error.to_string())?
            .unwrap_or_default();
        if log.contains(LOST_GPU) {
            return Err(format!(
                "the cache server {cache} lost track of the GPUs (its log says \"{LOST_GPU}\"). Restart the cache server, then the engines, then the router with the Restart buttons on this page, and press Continue to check again"
            ));
        }
    }
    Ok(finished_note(row))
}

fn finished_note(row: &ChangeRow) -> String {
    let engine = &row.engine;
    let served = engine::served_name(&row.wanted).unwrap_or(engine);
    let done = match row.kind {
        ChangeKind::SwitchModel => format!(
            "{engine} now serves {served}. Chat and the model lists show it already; tell people the new model name."
        ),
        ChangeKind::ChangeSettings => {
            format!("{engine} runs with its new settings and the router found it.")
        }
        ChangeKind::AddEngine => format!("{engine} serves {served} on the {} tier.", row.tier),
        ChangeKind::RemoveEngine => format!(
            "{engine} is removed. Its model volume and files are kept; the runbook Clean up after removing an engine says what to do with them."
        ),
    };
    if row.rolled_back {
        format!("Rolled back. {done}")
    } else {
        format!("Finished. {done}")
    }
}

fn stopped_note(row: &ChangeRow, error: &str) -> String {
    let step = row.steps_done.saturating_add(1);
    let title = row.current().map_or("", |(_, act)| act.title());
    let undo = match row.kind {
        ChangeKind::SwitchModel => "put the previous model back",
        ChangeKind::ChangeSettings => "put the previous settings back",
        ChangeKind::AddEngine => "remove the new engine again",
        ChangeKind::RemoveEngine => "create the engine again",
    };
    format!(
        "Stopped at step {step} of {} ({title}): {error}. Press Continue to try step {step} again once the cause is fixed, or Roll back to {undo}.",
        row.step_count
    )
}

fn view(row: ChangeRow, names: &Names, waiting: Option<String>) -> ChangeView {
    let done = usize::try_from(row.steps_done).unwrap_or(0);
    let state = match (row.finished(), row.stopped.is_some()) {
        (true, true) => ChangeState::Closed,
        (true, false) => ChangeState::Finished,
        (false, true) => ChangeState::Stopped,
        (false, false) => ChangeState::Running,
    };
    let steps = row
        .kind
        .steps()
        .iter()
        .enumerate()
        .map(|(at, &(_, act))| StepView {
            title: act.title(),
            state: match at.cmp(&done) {
                std::cmp::Ordering::Less => StepState::Done,
                std::cmp::Ordering::Equal if row.stopped.is_some() => StepState::Stopped,
                std::cmp::Ordering::Equal => StepState::Current,
                std::cmp::Ordering::Greater => StepState::ToDo,
            },
        })
        .collect();
    let is_waiting = waiting.is_some();
    let note = match (&state, waiting, &row.stopped) {
        (_, Some(note), _) => note,
        (ChangeState::Finished, None, _) => finished_note(&row),
        (_, None, Some(stopped)) => stopped.clone(),
        (_, None, None) => format!(
            "Step {} of {}: {}.",
            row.steps_done.saturating_add(1),
            row.step_count,
            row.current().map_or("", |(_, act)| act.title())
        ),
    };
    ChangeView {
        id: row.id,
        kind: row.kind,
        rolled_back: row.rolled_back,
        state,
        steps,
        note,
        waiting: is_waiting,
        started_by: names.person(row.started_by),
        started_at: row.created_at,
        last_by: names.person(row.updated_by),
        last_at: row.updated_at,
        tier: row.tier,
        engine: row.engine,
        reason: row.reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: ChangeKind) -> ChangeRow {
        let now = OffsetDateTime::UNIX_EPOCH;
        ChangeRow {
            id: Uuid::nil(),
            kind,
            tier: "student".to_owned(),
            engine: "student-llm".to_owned(),
            wanted: json!({ "new": true }),
            previous: json!({ "new": false }),
            reason: "New term".to_owned(),
            steps_done: 3,
            step_count: kind.step_count(),
            stopped: Some("Stopped".to_owned()),
            rolled_back: false,
            started_by: Uuid::nil(),
            updated_by: Uuid::nil(),
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn a_switch_stops_the_engine_first_and_restarts_the_router_last() {
        let titles = ChangeKind::SwitchModel.step_titles();

        assert_eq!(titles.first(), Some(&"Stop the engine"));
        assert_eq!(
            titles.get(4),
            Some(&"Restart the router so it finds the engines")
        );
        assert_eq!(titles.last(), Some(&"Check that the tier answers"));
    }

    #[test]
    fn rolling_back_runs_the_opposite_change_from_the_first_step() {
        let mut added = row(ChangeKind::AddEngine);

        roll_back(&mut added);

        assert_eq!(added.kind, ChangeKind::RemoveEngine);
        assert_eq!(added.wanted, json!({ "new": false }));
        assert_eq!(added.steps_done, 0);
        assert_eq!(added.stopped, None);
        assert!(added.rolled_back);
    }

    #[test]
    fn a_stopped_change_says_where_it_stopped_and_how_to_go_on() {
        let switch = row(ChangeKind::SwitchModel);

        let note = stopped_note(&switch, "the cluster refused to delete deployments");

        assert_eq!(
            note,
            "Stopped at step 4 of 6 (Recreate the engine so it starts with them): the cluster refused to delete deployments. Press Continue to try step 4 again once the cause is fixed, or Roll back to put the previous model back."
        );
    }

    #[test]
    fn finds_a_setting_however_deep_it_is_kept() {
        let spec = json!({ "lmcache": { "server": { "maxGpuWorkers": 1 } }, "port": 81 });

        assert_eq!(
            locate(&spec, "maxGpuWorkers"),
            Some(vec![
                "lmcache".to_owned(),
                "server".to_owned(),
                "maxGpuWorkers".to_owned()
            ])
        );
        assert_eq!(locate(&spec, "transferMode"), None);
    }
}
