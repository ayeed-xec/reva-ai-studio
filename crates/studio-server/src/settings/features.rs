use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use studio_auth::session::Principal;
use studio_plugin::{
    Caller, Features, JobHandler, NavEntry, Permission, Persona, Plugin, PluginState, PolicyField,
    Problem, Routes,
};

use super::SettingsError;
use super::store::{self, FeatureChange, Saved};
use crate::registry::{ALWAYS_ON, Registry};

const SWITCH: &str = "on";
const TURNED_OFF: &str = "This feature is turned off by your administrator.";

pub const NAV: NavEntry = NavEntry {
    section: "Administration",
    label: "Features",
    path: "/admin/settings/features",
    permission: Permission::FEATURES_MANAGE,
};

pub const RESEARCHER_PHASE: &str = "researcher";

pub const RESEARCHER_PLUGINS: [&str; 4] = ["booking", "kaggle", "models", "queue"];

const OFF_UNTIL_TURNED_ON: [&str; 1] = [RESEARCHER_PHASE];

pub struct ResearcherPhase;

impl Plugin for ResearcherPhase {
    fn id(&self) -> &'static str {
        RESEARCHER_PHASE
    }

    fn title(&self) -> &'static str {
        "Researcher phase"
    }

    fn summary(&self) -> &'static str {
        "Book a GPU, training jobs, the training queue, My models, Kaggle and OneDrive. Leave this off until researchers join."
    }

    fn permissions(&self) -> &'static [Permission] {
        &[]
    }

    fn routes(&self) -> Routes {
        Routes::new()
    }
}

pub fn shows(features: &Features, plugin: &str) -> bool {
    features.is_on(plugin)
        && (features.is_on(RESEARCHER_PHASE) || !RESEARCHER_PLUGINS.contains(&plugin))
}

#[derive(Clone)]
pub struct FeatureList {
    plugins: Arc<[Arc<dyn Plugin>]>,
    while_off: Arc<BTreeSet<&'static str>>,
}

#[derive(Clone)]
pub(crate) struct Desk {
    list: FeatureList,
    state: PluginState,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    on: bool,
    #[serde(default)]
    policy: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FeatureForm {
    on: bool,
    #[serde(default)]
    policy: BTreeMap<String, Value>,
}

#[derive(Serialize)]
pub(crate) struct FeaturesView {
    features: Vec<FeatureCard>,
}

#[derive(Serialize)]
pub(crate) struct FeatureCard {
    id: &'static str,
    title: &'static str,
    summary: &'static str,
    always_on: bool,
    on: bool,
    saved: Option<Saved>,
    policies: Vec<PolicyView>,
}

#[derive(Serialize)]
struct PolicyView {
    #[serde(flatten)]
    field: PolicyField,
    value: Value,
}

#[derive(Serialize)]
pub(crate) struct FeatureSaved {
    feature: FeatureCard,
    changes: Vec<ChangeView>,
}

#[derive(Serialize)]
struct ChangeView {
    field: String,
    label: String,
    before: Value,
    after: Value,
}

#[derive(Serialize)]
pub(crate) struct RunningWork {
    work: Vec<String>,
}

impl FeatureList {
    pub fn new(registry: &Registry, extra: impl IntoIterator<Item = Arc<dyn Plugin>>) -> Self {
        let while_off = registry
            .jobs()
            .iter()
            .filter(|handler| handler.runs_while_off())
            .map(JobHandler::kind)
            .collect();
        Self {
            plugins: registry
                .plugins()
                .cloned()
                .chain(extra)
                .chain([Arc::new(ResearcherPhase) as Arc<dyn Plugin>])
                .collect(),
            while_off: Arc::new(while_off),
        }
    }

    fn find(&self, id: &str) -> Option<&Arc<dyn Plugin>> {
        self.plugins.iter().find(|plugin| plugin.id() == id)
    }

    pub(crate) fn admit(&self, features: &Features, mut principal: Principal) -> Principal {
        let policy = features.policy();
        let persona = Persona::of(&principal.roles);
        let withheld: BTreeSet<&'static str> = self
            .plugins
            .iter()
            .flat_map(|plugin| plugin.withheld(&policy, persona))
            .map(Permission::name)
            .collect();
        principal.grants.retain(|grant| {
            features.owner_is_on(&grant.permission) && !withheld.contains(grant.permission.as_str())
        });
        principal
    }
}

impl Desk {
    pub(crate) fn new(list: FeatureList, state: PluginState) -> Self {
        Self { list, state }
    }
}

pub(crate) fn routes() -> Routes<Desk> {
    let manage = Permission::FEATURES_MANAGE;
    Routes::new()
        .route("/features", manage, get(list))
        .route("/features/{feature}", manage, put(save))
        .route(
            "/features/{feature}/running-work",
            manage,
            get(running_work),
        )
}

#[derive(Clone)]
pub(crate) struct Switch {
    features: Features,
    feature: &'static str,
}

impl Switch {
    pub(crate) fn new(features: Features, feature: &'static str) -> Self {
        Self { features, feature }
    }
}

pub(crate) async fn guard(State(switch): State<Switch>, request: Request, next: Next) -> Response {
    if switch.features.is_on(switch.feature) {
        next.run(request).await
    } else {
        Problem::new(StatusCode::FORBIDDEN, "feature_off", TURNED_OFF).into_response()
    }
}

pub async fn load(
    pool: &PgPool,
    list: &FeatureList,
    features: &Features,
) -> Result<(), SettingsError> {
    for plugin in list.plugins.iter() {
        let id = plugin.id();
        let Some((value, _)) = store::saved(pool, &name(id)).await? else {
            if OFF_UNTIL_TURNED_ON.contains(&id) {
                features.switch(id, false);
            }
            continue;
        };
        let stored: Stored = serde_json::from_value(value)?;
        if !stored.on && !ALWAYS_ON.contains(&id) {
            tracing::warn!(
                feature = id,
                "this feature is turned off on the Features screen"
            );
            features.switch(id, false);
        }
        for (key, value) in &stored.policy {
            let Some(field) = plugin.policies().iter().find(|field| field.key == key) else {
                continue;
            };
            if let Err(error) = features.set(field, value) {
                tracing::warn!(feature = id, %key, %error, "a saved feature policy was not used");
            }
        }
    }
    Ok(())
}

async fn list(State(desk): State<Desk>) -> Result<Json<FeaturesView>, SettingsError> {
    let mut features = Vec::with_capacity(desk.list.plugins.len());
    for plugin in desk.list.plugins.iter() {
        features.push(card(&desk, plugin.as_ref()).await?);
    }
    Ok(Json(FeaturesView { features }))
}

async fn card(desk: &Desk, plugin: &dyn Plugin) -> Result<FeatureCard, SettingsError> {
    let id = plugin.id();
    let policy = desk.state.policy();
    let saved = store::saved(desk.state.db.pool(), &name(id))
        .await?
        .map(|(_, saved)| saved);
    Ok(FeatureCard {
        id,
        title: plugin.title(),
        summary: plugin.summary(),
        always_on: ALWAYS_ON.contains(&id),
        on: desk.state.features.is_on(id),
        saved,
        policies: plugin
            .policies()
            .iter()
            .map(|field| PolicyView {
                field: *field,
                value: policy.value(field),
            })
            .collect(),
    })
}

async fn save(
    State(desk): State<Desk>,
    caller: Caller,
    Path(feature): Path<String>,
    Json(form): Json<FeatureForm>,
) -> Result<Json<FeatureSaved>, SettingsError> {
    let plugin = desk
        .list
        .find(&feature)
        .ok_or(SettingsError::UnknownFeature)?;
    let id = plugin.id();
    let always_on = ALWAYS_ON.contains(&id);
    if always_on && !form.on {
        return Err(SettingsError::AlwaysOn(plugin.title()));
    }
    let mut chosen = Vec::with_capacity(form.policy.len());
    for (key, value) in &form.policy {
        let field = plugin
            .policies()
            .iter()
            .find(|field| field.key == key)
            .ok_or_else(|| {
                SettingsError::Invalid(format!("{} has no setting called {key}.", plugin.title()))
            })?;
        let value = field
            .check(value)
            .map_err(|error| SettingsError::Invalid(error.to_string()))?;
        chosen.push((field, value));
    }
    let changes = changes(&desk, id, form.on, &chosen);
    if !changes.is_empty() {
        keep(&desk, &caller, id, form.on || always_on, &chosen, &changes).await?;
        for (field, value) in &chosen {
            desk.state
                .features
                .set(field, value)
                .map_err(|error| SettingsError::Invalid(error.to_string()))?;
        }
        if desk.state.features.is_on(id) != form.on {
            tracing::warn!(
                feature = id,
                on = form.on,
                "an administrator switched a feature"
            );
            desk.state.features.switch(id, form.on);
        }
    }
    Ok(Json(FeatureSaved {
        feature: card(&desk, plugin.as_ref()).await?,
        changes,
    }))
}

fn changes(desk: &Desk, id: &str, on: bool, chosen: &[(&PolicyField, Value)]) -> Vec<ChangeView> {
    let policy = desk.state.policy();
    let was_on = desk.state.features.is_on(id);
    let switched = (was_on != on).then(|| ChangeView {
        field: SWITCH.to_owned(),
        label: "Turned on".to_owned(),
        before: Value::Bool(was_on),
        after: Value::Bool(on),
    });
    switched
        .into_iter()
        .chain(chosen.iter().filter_map(|(field, value)| {
            let before = policy.value(field);
            (&before != value).then(|| ChangeView {
                field: field.key.to_owned(),
                label: field.label.to_owned(),
                before,
                after: value.clone(),
            })
        }))
        .collect()
}

async fn keep(
    desk: &Desk,
    caller: &Caller,
    id: &str,
    on: bool,
    chosen: &[(&PolicyField, Value)],
    changes: &[ChangeView],
) -> Result<(), SettingsError> {
    let pool = desk.state.db.pool();
    let now = desk.state.clock.now();
    let by = caller.user().as_uuid();
    let mut policy = match store::saved(pool, &name(id)).await? {
        Some((value, _)) => serde_json::from_value::<Stored>(value)?.policy,
        None => Map::new(),
    };
    for (field, value) in chosen {
        policy.insert(field.key.to_owned(), value.clone());
    }
    let value = json!(Stored { on, policy });
    let mut transaction = pool.begin().await?;
    store::save(&mut *transaction, &name(id), &value, by, now).await?;
    for change in changes {
        store::record_change(
            &mut *transaction,
            &FeatureChange {
                feature: id,
                field: &change.field,
                before: &change.before,
                after: &change.after,
            },
            by,
            now,
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(())
}

async fn running_work(
    State(desk): State<Desk>,
    Path(feature): Path<String>,
) -> Result<Json<RunningWork>, SettingsError> {
    let plugin = desk
        .list
        .find(&feature)
        .ok_or(SettingsError::UnknownFeature)?;
    let mut work = plugin
        .running_work(desk.state.clone())
        .await
        .map_err(SettingsError::Work)?;
    let kinds: Vec<String> = plugin
        .jobs()
        .iter()
        .map(JobHandler::kind)
        .filter(|kind| !desk.list.while_off.contains(kind))
        .map(str::to_owned)
        .collect();
    match store::waiting_jobs(desk.state.db.pool(), &kinds).await? {
        0 => {}
        1 => work.push(
            "1 background task is waiting. It waits while this is off and runs when it is back on."
                .to_owned(),
        ),
        many => work.push(format!(
            "{many} background tasks are waiting. They wait while this is off and run when it is back on."
        )),
    }
    Ok(Json(RunningWork { work }))
}

fn name(feature: &str) -> String {
    format!("features.{feature}")
}
