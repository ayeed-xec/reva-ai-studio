use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use studio_auth::roles;
use studio_auth::sealed::SealedSecrets;
use studio_db::TestDb;
use studio_plugin::Plugin;
use studio_server::adapters::{OneDriveLink, Ports, optional_plugins};
use studio_server::config::Config;
use studio_server::identity;
use studio_server::registry::{self, Registry};
use uuid::Uuid;

use crate::support::TestResult;

const MANIFEST_SCHEMA: &str =
    include_str!("../../../../spec/plugin-protocol/v1/manifest.schema.json");

const EVERY_PLUGIN: &str = r#"
    [server]
    listen = "127.0.0.1:8080"
    metrics_listen = "127.0.0.1:9464"
    public_url = "https://studio.example.org"

    [database]
    url_file = "/etc/reva-studio/database_url"

    [identity]
    adapter = "local"

    [inference]
    adapter = "fake"

    [metrics]
    adapter = "fake"

    [blobs]
    adapter = "fake"

    [plugins]
    enabled = ["grading", "booking", "finetune", "queue", "notebooks", "datasets", "clusterops", "models", "kaggle"]

    [compute]
    adapter = "fake"
    namespaces = ["reva-finetune", "reva-sessions"]

    [grading]
    adapter = "fake"

    [grants]
    adapter = "fake"
    student_minutes = 600
    researcher_minutes = 1200

    [booking]
    utc_offset = "+05:30"
    days_ahead = 3
    reconcile_namespaces = ["reva-sessions"]
    slices = [
        { id = "R1", node = "gpu-node-a", gpu = 0, mig_instance = 1, size_gb = 48, pool = "researcher", resource = "nvidia.com/mig-2g.48gb", purpose = "Researcher sessions", bookable = true },
    ]

    [booking.researcher]
    opens_hour = 8
    closes_hour = 20
    slot_hours = 4

    [booking.sessions]
    namespace = "reva-sessions"
    image = "registry.example.org/reva/gpu-session:1"
    command = ["start-session"]
    memory_mib = 16384
    stop_grace_seconds = 120

    [finetune]
    namespace = "reva-finetune"
    trainer_image = "registry.example.org/reva/trainer:2026.11"
    trainer_command = ["python", "-m", "reva_train"]
    artefact_root = "/artefacts/finetune"
    memory_mib = 16384
    models = [
        { id = "Qwen/Qwen2.5-0.5B", label = "Qwen2.5 0.5B", parameters_millions = 494 },
    ]

    [queue]
    namespace = "reva-finetune"
    local_queue = "researcher-jobs"
    gpu_resource = "nvidia.com/mig-2g.48gb"
    pool_shares = 3
    memory_mib = 65536
    checkpoint_root = "/checkpoints"
    checkpoint_claim = "researcher-checkpoints"
    max_run_hours = 72
    utc_offset = "+05:30"
    images = ["registry.example.org/reva/pytorch:1"]

    [notebooks]
    browser_assets = "/srv/jupyterlite"

    [datasets]
    root = "/var/lib/reva-studio/datasets"
    claim = "studio-datasets"
    student_quota_gib = 2
    researcher_quota_gib = 50
    max_file_gib = 10

    [models]
    root = "/var/lib/reva-studio/models"
    claim = "researcher-models"
    namespace = "reva-finetune"
    engine_image = "vllm/vllm-openai:v0.10.1"
    copy_image = "registry.example.org/reva/helper:1"

    [clusterops]
    api_url = "https://cluster.example.org"
    token_file = "__TOKEN__"
    dry_run_only = true
    pool_label = "reva.example.org/pool"
    gpu_resources = ["nvidia.com/gpu"]
    watched_namespaces = ["reva-inference", "reva-finetune", "reva-sessions"]
    alertmanager = "cattle-monitoring-system/alertmanager:9093"
    prometheus = "cattle-monitoring-system/prometheus:9090"
    grafana_url = "https://grafana.example.org"
    rancher_url = "https://cluster.example.org"
    session_host = "gpu.example.org"

    [clusterops.serving]
    tiers = ["student", "researcher"]
    data_dir = "/mnt/reva-data"
    helper_image = "registry.example.org/reva/helper:1"
"#;

fn cluster_token() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("studio-declared-{}", Uuid::new_v4()));
    fs::write(&path, "fixture cluster token\n")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

async fn every_plugin(database: &TestDb) -> Result<Registry, Box<dyn std::error::Error>> {
    Ok(Registry::new(every_available(database).await?)?)
}

async fn every_available(
    database: &TestDb,
) -> Result<Vec<Box<dyn Plugin>>, Box<dyn std::error::Error>> {
    let token = cluster_token()?;
    let text = EVERY_PLUGIN.replace("__TOKEN__", &token.display().to_string());
    let mut config = Config::parse(&text, Path::new("studio.toml"))?;
    let pool = database.db().pool();
    let key = std::env::temp_dir().join(format!("studio-declared-key-{}", Uuid::new_v4()));
    let secrets = SealedSecrets::open(pool.clone(), &key).await?;
    let ports = Ports::from_config(
        config.inference.as_ref(),
        config.metrics.as_ref(),
        &config.blobs,
        &config.notifications,
        pool,
    )?;
    let mut available = registry::compiled_in(&ports, Vec::new())?;
    available.extend(optional_plugins(
        &mut config,
        &ports,
        pool,
        OneDriveLink {
            app: None,
            secrets: Some(Arc::new(secrets)),
        },
    )?);
    fs::remove_file(key)?;
    fs::remove_file(token)?;
    Ok(available)
}

fn production_plugins() -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/k8s/studio.toml");
    let text = fs::read_to_string(path)?;
    let table: toml::Table = toml::from_str(&text)?;
    let enabled = table
        .get("plugins")
        .and_then(|plugins| plugins.get("enabled"))
        .and_then(toml::Value::as_array)
        .ok_or("deploy/k8s/studio.toml enables no plugins")?;
    Ok(enabled
        .iter()
        .filter_map(toml::Value::as_str)
        .map(str::to_owned)
        .collect())
}

#[tokio::test]
async fn every_permission_a_built_in_role_grants_is_declared_by_a_plugin() -> TestResult {
    let database = TestDb::new().await?;
    let registry = every_plugin(&database).await?;

    let unknown = roles::unknown_permissions(database.db().pool(), &registry.catalogue()).await?;

    assert_eq!(unknown, Vec::<String>::new());
    Ok(())
}

#[tokio::test]
async fn the_built_in_table_lists_every_plugin_with_the_permissions_it_declares() -> TestResult {
    let database = TestDb::new().await?;
    let registry = every_plugin(&database).await?;

    let declared: BTreeSet<(&str, Vec<&str>)> = registry
        .plugins()
        .map(|plugin| {
            (
                plugin.id(),
                plugin.permissions().iter().map(|p| p.name()).collect(),
            )
        })
        .collect();
    let table: BTreeSet<(&str, Vec<&str>)> = registry::BUILT_IN
        .iter()
        .map(|(id, permissions)| (*id, permissions.iter().map(|p| p.name()).collect()))
        .collect();

    assert_eq!(table, declared);
    Ok(())
}

#[tokio::test]
async fn the_shipped_roles_warn_of_nothing_with_the_production_plugins() -> TestResult {
    let database = TestDb::new().await?;
    let enabled = production_plugins()?;
    let registry = Registry::enabled(every_available(&database).await?, &enabled)?;

    let grants = identity::undeclared_grants(database.db().pool(), &registry.catalogue()).await?;

    assert_eq!(grants.unknown, Vec::<String>::new());
    let owners: Vec<Option<&str>> = grants
        .turned_off
        .iter()
        .map(|name| registry::built_in_plugin_declaring(name))
        .collect();
    assert!(
        owners
            .iter()
            .all(|owner| owner.is_some_and(|id| !enabled.iter().any(|on| on == id)))
    );
    Ok(())
}

#[tokio::test]
async fn a_granted_permission_no_built_in_plugin_declares_still_warns() -> TestResult {
    let database = TestDb::new().await?;
    let registry = Registry::enabled(every_available(&database).await?, &production_plugins()?)?;
    sqlx::query(
        "INSERT INTO role_permissions (role_id, permission) \
         SELECT id, 'ghost.haunt' FROM roles WHERE key = 'admin'",
    )
    .execute(database.db().pool())
    .await?;

    let grants = identity::undeclared_grants(database.db().pool(), &registry.catalogue()).await?;

    assert_eq!(grants.unknown, ["ghost.haunt"]);
    assert!(!grants.turned_off.iter().any(|name| name == "ghost.haunt"));
    Ok(())
}

#[tokio::test]
async fn every_permission_an_extension_may_request_is_declared_by_a_plugin() -> TestResult {
    let database = TestDb::new().await?;
    let registry = every_plugin(&database).await?;
    let catalogue = registry.catalogue();
    let schema: Value = serde_json::from_str(MANIFEST_SCHEMA)?;
    let names = schema
        .pointer("/$defs/permission/enum")
        .and_then(Value::as_array)
        .ok_or("the manifest schema lists no permissions")?;

    let undeclared: BTreeSet<&str> = names
        .iter()
        .filter_map(Value::as_str)
        .filter(|name| catalogue.find(name).is_none())
        .collect();

    assert_ne!(names.len(), 0);
    assert_eq!(undeclared, BTreeSet::new());
    Ok(())
}

fn web_routes() -> Result<String, Box<dyn std::error::Error>> {
    let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/src/plugins");
    let mut text = String::new();
    for entry in fs::read_dir(plugins)? {
        let index = entry?.path().join("index.tsx");
        if index.is_file() {
            text.push_str(&fs::read_to_string(index)?.replace('"', "'"));
        }
    }
    Ok(text)
}

#[tokio::test]
async fn every_menu_entry_opens_a_page_of_the_web_app() -> TestResult {
    let database = TestDb::new().await?;
    let registry = every_plugin(&database).await?;
    let routes = web_routes()?;

    let dead: BTreeSet<&str> = registry
        .navigation()
        .into_iter()
        .map(|(_, entry)| entry.path)
        .filter(|path| {
            !routes.contains(&format!(
                "path: '{}', element",
                path.trim_start_matches('/')
            ))
        })
        .collect();

    assert_ne!(registry.navigation().len(), 0);
    assert_eq!(dead, BTreeSet::new());
    Ok(())
}

fn shape(path: &str) -> String {
    path.split('/')
        .map(|part| if part.starts_with('{') { "{}" } else { part })
        .collect::<Vec<_>>()
        .join("/")
}

#[tokio::test]
async fn every_plugin_address_the_web_calls_is_served() -> TestResult {
    let database = TestDb::new().await?;
    let registry = every_plugin(&database).await?;
    let document: Value = serde_json::from_str(&fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/api/openapi.json"),
    )?)?;
    let served: BTreeSet<String> = registry
        .routes()
        .flat_map(|(id, routes)| {
            routes
                .iter()
                .map(|route| shape(&format!("/api/{id}{}", route.path())))
                .collect::<Vec<_>>()
        })
        .collect();
    let ids: BTreeSet<&str> = registry.ids().collect();

    let unserved: BTreeSet<&str> = document
        .get("paths")
        .and_then(Value::as_object)
        .ok_or("the API document lists no paths")?
        .keys()
        .map(String::as_str)
        .filter(|path| path.split('/').nth(2).is_some_and(|id| ids.contains(id)))
        .filter(|path| !served.contains(&shape(path)))
        .collect();

    assert_ne!(served.len(), 0);
    assert_eq!(unserved, BTreeSet::new());
    Ok(())
}
