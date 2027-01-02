use std::error::Error;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_compute::fakes::InMemoryCompute;
use studio_compute::labels::Labels;
use studio_compute::names::{Namespace, ResourceName};
use studio_compute::node::{GpuNode, GpuResource};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::Workload;
use studio_db::TestDb;
use studio_plugin::{
    Caller, Clock, EventBus, JobHandler, ManualClock, Permission, Plugin, PluginState, UserId,
};
use studio_ports::fakes::InMemoryDatasets;
use studio_ports::gpu::NodeName;
use studio_queue::bookings::{BookedShares, BookingsUnavailable};
use studio_queue::config::{QueueConfig, Settings};
use studio_queue::{APPROVE_WINDOW, Queue, SUBMIT};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

pub const NAMESPACE: &str = "reva-finetune";
pub const SHARE: &str = "nvidia.com/mig-2g.48gb";
const ADMIT_JOBS: &str = "queue.admit_jobs";
pub const IMAGE: &str = "registry.example.org/reva/pytorch:2.5";
const MONDAY_NINE_PM_IST: i64 = 1_796_052_600;
const CONFIG: &str = r#"
    namespace = "reva-finetune"
    local_queue = "researcher-jobs"
    gpu_resource = "nvidia.com/mig-2g.48gb"
    pool_shares = 4
    memory_mib = 65536
    checkpoint_root = "/checkpoints/"
    checkpoint_claim = "researcher-checkpoints"
    max_run_hours = 72
    utc_offset = "+05:30"
    images = ["registry.example.org/reva/pytorch:2.5", "registry.example.org/reva/jax:0.4"]
"#;

#[derive(Default)]
pub struct DueBookings {
    due: AtomicU32,
    spent: AtomicU32,
    ahead: Mutex<Vec<(OffsetDateTime, OffsetDateTime)>>,
}

impl DueBookings {
    pub fn spend_all_but(&self, minutes: u32) {
        self.spent.store(u32::MAX - minutes, Ordering::SeqCst);
    }

    pub fn set(&self, shares: u32) {
        self.due.store(shares, Ordering::SeqCst);
    }

    pub fn book(&self, starts_at: OffsetDateTime, ends_at: OffsetDateTime) {
        self.ahead
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((starts_at, ends_at));
    }
}

#[async_trait]
impl BookedShares for DueBookings {
    async fn booked_between(
        &self,
        _resource: &ResourceName,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<u32, BookingsUnavailable> {
        let ahead = self
            .ahead
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(starts_at, ends_at)| *starts_at < to && *ends_at > from)
            .count();
        Ok(self
            .due
            .load(Ordering::SeqCst)
            .saturating_add(u32::try_from(ahead).unwrap_or(u32::MAX)))
    }

    async fn gpu_minutes_left(&self, _holder: Uuid) -> Result<u32, BookingsUnavailable> {
        Ok(u32::MAX - self.spent.load(Ordering::SeqCst))
    }
}

pub struct Lab {
    pub compute: Arc<InMemoryCompute>,
    pub bookings: Arc<DueBookings>,
    pub library: Arc<InMemoryDatasets>,
    pub clock: Arc<ManualClock>,
    app: Router,
    admission: JobHandler,
    state: PluginState,
    database: TestDb,
}

pub struct Person {
    pub caller: Caller,
}

pub struct Answer {
    pub status: StatusCode,
    pub body: Value,
}

impl Answer {
    pub fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }
}

pub fn settings(text: &str) -> Result<Settings, Box<dyn Error>> {
    let config: QueueConfig = toml::from_str(text)?;
    Ok(Settings::try_from(config)?)
}

pub async fn lab(shares_in_use: u32) -> Result<Lab, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_PM_IST)?,
    ));
    let compute = Arc::new(
        InMemoryCompute::new([Namespace::new(NAMESPACE)?]).with_node(GpuNode {
            name: NodeName::new("worker-1")?,
            schedulable: true,
            gpus: vec![GpuResource {
                resource: ResourceName::new(SHARE)?,
                capacity: 4,
                allocatable: 4,
                in_use: shares_in_use,
            }],
        }),
    );
    let bookings = Arc::new(DueBookings::default());
    let library = Arc::new(InMemoryDatasets::new().on_claim("studio-datasets"));
    let plugin = Queue::new(
        settings(CONFIG)?,
        compute.clone(),
        bookings.clone(),
        library.clone(),
    );
    let shared_clock: Arc<dyn Clock> = clock.clone();
    let state = PluginState::new(database.db().clone(), EventBus::new([]), shared_clock);
    let admission = plugin
        .jobs()
        .into_iter()
        .find(|handler| handler.kind() == ADMIT_JOBS)
        .ok_or("the queue has no admission job")?;
    let routes = plugin
        .routes()
        .into_iter()
        .fold(Router::new(), |router, route| {
            let permission = route.permission();
            router.route(
                route.path(),
                route
                    .into_handler()
                    .route_layer(from_fn(move |request, next| {
                        require(permission, request, next)
                    })),
            )
        });
    Ok(Lab {
        compute,
        bookings,
        library,
        clock,
        app: Router::new().nest("/api/queue", routes.with_state(state.clone())),
        admission,
        state,
        database,
    })
}

async fn require(permission: Permission, request: Request, next: Next) -> Response {
    let permitted = request
        .extensions()
        .get::<Caller>()
        .is_some_and(|caller| caller.holds(permission));
    if permitted {
        next.run(request).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

impl Lab {
    pub async fn admit(&self) -> Result<(), Box<dyn Error>> {
        self.admission
            .run(json!({}), self.state.clone())
            .await
            .map_err(|failure| failure.to_string())?;
        Ok(())
    }

    pub fn admission_runs_every_minute(&self) -> bool {
        self.admission.runs_every_minute()
    }

    pub async fn admission_jobs_waiting(&self) -> Result<i64, Box<dyn Error>> {
        Ok(
            sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = $1 AND state = 'queued'")
                .bind(ADMIT_JOBS)
                .fetch_one(self.pool())
                .await?,
        )
    }

    pub fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }

    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    pub async fn researcher(&self) -> Result<Person, Box<dyn Error>> {
        self.person("researcher", &[SUBMIT]).await
    }

    pub async fn admin(&self) -> Result<Person, Box<dyn Error>> {
        self.person("admin", &[APPROVE_WINDOW]).await
    }

    async fn person(
        &self,
        persona: &str,
        permissions: &[Permission],
    ) -> Result<Person, Box<dyn Error>> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, $2)")
            .bind(id)
            .bind(format!("Fixture {persona}"))
            .execute(self.pool())
            .await?;
        Ok(Person {
            caller: Caller::new(UserId::from_uuid(id), permissions.iter().copied()),
        })
    }

    pub async fn send(
        &self,
        person: &Person,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        let builder = Request::builder()
            .method(method)
            .uri(format!("/api/queue{path}"))
            .extension(person.caller.clone());
        let request = match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(body)?))?,
            None => builder.body(Body::empty())?,
        };
        let response = self.app.clone().oneshot(request).await?;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await?;
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)?
        };
        Ok(Answer { status, body })
    }

    pub async fn post(
        &self,
        person: &Person,
        path: &str,
        body: &Value,
    ) -> Result<Answer, Box<dyn Error>> {
        self.send(person, Method::POST, path, Some(body)).await
    }

    pub async fn submitted(&self, person: &Person, job: &Value) -> Result<String, Box<dyn Error>> {
        let answer = self.post(person, "/jobs", job).await?;
        if answer.status != StatusCode::CREATED {
            return Err(format!("submitting answered {}: {}", answer.status, answer.body).into());
        }
        Ok(answer.body["id"]
            .as_str()
            .ok_or("the submitted job has no id")?
            .to_owned())
    }

    pub async fn board(&self, person: &Person) -> Result<Value, Box<dyn Error>> {
        let answer = self.send(person, Method::GET, "/board", None).await?;
        if answer.status != StatusCode::OK {
            return Err(format!("the board answered {}: {}", answer.status, answer.body).into());
        }
        Ok(answer.body)
    }

    pub async fn job_on_board(&self, person: &Person, id: &str) -> Result<Value, Box<dyn Error>> {
        Ok(self.board(person).await?["jobs"]
            .as_array()
            .and_then(|jobs| jobs.iter().find(|job| job["id"] == id))
            .cloned()
            .ok_or("the job is not on the board")?)
    }

    pub async fn workloads(&self) -> Result<Vec<Workload>, Box<dyn Error>> {
        Ok(self
            .compute
            .list_workloads(&Namespace::new(NAMESPACE)?, &Labels::new())
            .await?)
    }

    pub async fn job_specs(&self) -> Result<Vec<Value>, Box<dyn Error>> {
        Ok(
            sqlx::query_scalar("SELECT job_spec FROM queue_jobs ORDER BY queued_at")
                .fetch_all(self.pool())
                .await?,
        )
    }
}

pub fn job(name: &str, shares: u32) -> Value {
    json!({
        "name": name,
        "image": IMAGE,
        "command": ["python", "train.py", "--epochs", "10"],
        "gpu_shares": shares,
        "max_run_hours": 8,
        "checkpoint_folder": name,
    })
}

pub fn checkpoint_argument(workload: &Workload) -> Option<&str> {
    workload.spec.env.get("CHECKPOINT_DIR").map(String::as_str)
}
