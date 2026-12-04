use std::error::Error;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::{Extension, Router};
use serde_json::{Value, json};
use studio_auth::secret::SecretSource;
use studio_clusterops::config::{ClusteropsConfig, Console, ServingConfig};
use studio_clusterops::{Clusterops, HIGH_RISK, READ, WRITE};
use studio_db::TestDb;
use studio_plugin::{
    Caller, Catalogue, Clock, EventBus, ManualClock, Permission, Plugin, PluginState, UserId,
};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

use crate::cluster::MockCluster;

pub type TestResult = Result<(), Box<dyn Error>>;

pub struct Studio {
    pub db: TestDb,
    pub cluster: MockCluster,
    pub upload_dir: PathBuf,
    pub secrets: OnceLock<Arc<dyn SecretSource>>,
    token_file: PathBuf,
}

impl Studio {
    pub async fn start() -> Result<Self, Box<dyn Error>> {
        let token_file =
            std::env::temp_dir().join(format!("clusterops-token-{}", Uuid::new_v4().simple()));
        fs::write(&token_file, "test-token-not-a-secret")?;
        fs::set_permissions(&token_file, Permissions::from_mode(0o600))?;
        Ok(Self {
            db: TestDb::new().await?,
            cluster: MockCluster::start().await?,
            upload_dir: std::env::temp_dir()
                .join(format!("clusterops-uploads-{}", Uuid::new_v4().simple())),
            secrets: OnceLock::new(),
            token_file,
        })
    }

    pub fn console(&self, dry_run_only: bool) -> Result<Console, Box<dyn Error>> {
        let console = self.bare_console(dry_run_only)?;
        Ok(match self.secrets.get() {
            Some(secrets) => console.with_secrets(Arc::clone(secrets)),
            None => console,
        })
    }

    fn bare_console(&self, dry_run_only: bool) -> Result<Console, Box<dyn Error>> {
        Ok(Console::connect(ClusteropsConfig {
            api_url: self.cluster.root.clone(),
            token_file: self.token_file.clone().into(),
            dry_run_only,
            pool_label: "reva.miphi.ai/workload".to_owned(),
            gpu_resources: vec![
                "nvidia.com/gpu".to_owned(),
                "nvidia.com/mig-2g.48gb".to_owned(),
            ],
            watched_namespaces: vec!["reva-inference".to_owned(), "reva-finetune".to_owned()],
            alertmanager: "cattle-monitoring-system/alertmanager:9093".parse()?,
            prometheus: "cattle-monitoring-system/prometheus:9090".parse()?,
            grafana_url: "https://grafana.example.org/".parse()?,
            offload_dashboard: None,
            rancher_url: self.cluster.origin.clone(),
            rancher_cluster: "local".to_owned(),
            session_host: "researcher.example.org".to_owned(),
            session_port: 32222,
            serving: ServingConfig {
                tiers: vec!["student".to_owned(), "researcher".to_owned()],
                data_dir: "/mnt/reva-data".to_owned(),
                helper_image: "registry.example.org/reva/model-files:1".to_owned(),
                upload_dir: Some(self.upload_dir.clone()),
                gpu_memory_gib: 96,
                max_upload_gib: 1,
            },
        })?)
    }

    pub async fn person(&self, name: &str) -> Result<UserId, Box<dyn Error>> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, $2)")
            .bind(id)
            .bind(name)
            .execute(self.db.db().pool())
            .await?;
        Ok(UserId::from_uuid(id))
    }

    pub async fn recorded(&self) -> Result<Vec<(String, String, String)>, Box<dyn Error>> {
        Ok(sqlx::query_as(
            "SELECT kind, target, outcome::text FROM clusterops_actions ORDER BY created_at",
        )
        .fetch_all(self.db.db().pool())
        .await?)
    }

    pub async fn preview(&self, action: &Value) -> Result<(StatusCode, Value), Box<dyn Error>> {
        let user = self.person("Lakshmi Anand").await?;
        self.send(
            false,
            &administrator(user),
            Method::POST,
            "/actions/preview",
            Some(json!({ "action": action })),
        )
        .await
    }

    pub async fn apply(
        &self,
        caller: &Caller,
        dry_run_only: bool,
        action: &Value,
        reviewed: &Value,
        reason: &str,
        typed_name: Option<&str>,
    ) -> Result<(StatusCode, Value), Box<dyn Error>> {
        self.send(
            dry_run_only,
            caller,
            Method::POST,
            "/actions/apply",
            Some(json!({
                "action": action,
                "fingerprint": reviewed["fingerprint"],
                "reason": reason,
                "typed_name": typed_name,
            })),
        )
        .await
    }

    pub async fn send(
        &self,
        dry_run_only: bool,
        caller: &Caller,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<(StatusCode, Value), Box<dyn Error>> {
        self.send_bytes(
            dry_run_only,
            caller,
            method,
            path,
            body.map(|body| body.to_string().into_bytes()),
            "application/json",
        )
        .await
    }

    pub async fn send_bytes(
        &self,
        dry_run_only: bool,
        caller: &Caller,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        content_type: &str,
    ) -> Result<(StatusCode, Value), Box<dyn Error>> {
        let mut router = Router::new();
        for route in Clusterops::new(self.console(dry_run_only)?).routes() {
            let path = route.path();
            router = router.route(path, route.into_handler());
        }
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::starting_at(
            OffsetDateTime::from_unix_timestamp(1_796_115_600)?,
        ));
        let router = router
            .layer(Extension(caller.clone()))
            .layer(Extension(Catalogue::new([READ, WRITE, HIGH_RISK], [])))
            .with_state(PluginState::new(
                self.db.db().clone(),
                EventBus::new([]),
                clock,
            ));
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", content_type)
            .body(body.map_or_else(Body::empty, Body::from))?;
        let response = router.oneshot(request).await?;
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)?
        };
        Ok((status, value))
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        fs::remove_file(&self.token_file).ok();
        fs::remove_dir_all(&self.upload_dir).ok();
    }
}

pub fn holding(user: UserId, permissions: &[Permission]) -> Caller {
    Caller::new(user, permissions.iter().copied())
}

pub fn administrator(user: UserId) -> Caller {
    holding(user, &[READ, WRITE, HIGH_RISK])
}

pub fn operator(user: UserId) -> Caller {
    holding(user, &[READ, WRITE])
}

pub fn worker(name: &str, unschedulable: bool) -> Value {
    json!({
        "metadata": { "name": name, "labels": { "reva.miphi.ai/workload": "researcher" } },
        "spec": { "unschedulable": unschedulable },
        "status": {
            "allocatable": { "nvidia.com/mig-2g.48gb": "4", "cpu": "64" },
            "conditions": [{ "type": "Ready", "status": "True" }],
        },
    })
}

pub fn program(namespace: &str, name: &str, gpus: u32, owner: &str) -> Value {
    json!({
        "metadata": {
            "name": name,
            "namespace": namespace,
            "uid": format!("uid-{name}"),
            "ownerReferences": [{ "kind": owner, "name": "owner" }],
        },
        "spec": {
            "nodeName": "worker-1",
            "containers": [{
                "name": "main",
                "resources": { "limits": { "nvidia.com/mig-2g.48gb": gpus.to_string() } },
            }],
        },
        "status": { "phase": "Running", "containerStatuses": [{ "name": "main", "ready": true }] },
    })
}
