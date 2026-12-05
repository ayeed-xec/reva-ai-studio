use std::error::Error;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use sqlx::PgPool;
use studio_compute::fakes::{InMemoryCompute, InMemoryFinetune};
use studio_compute::finetune::{FinetuneSettings, OFFLOAD_CLAIMS};
use studio_compute::names::{Namespace, ResourceName};
use studio_db::TestDb;
use studio_finetune::booking::{BookedSlice, Booking, BookingId};
use studio_finetune::config::{FinetuneConfig, Settings};
use studio_finetune::{Finetune, INSPECT_JOBS, OPEN_LAB_WINDOW, RUN, RUN_RESEARCH};
use studio_plugin::events::NotificationRequested;
use studio_plugin::{
    Caller, Clock, EventBus, ManualClock, Permission, Plugin, PluginState, Scope, Subscription,
    UserId,
};
use studio_ports::fakes::{InMemoryDatasets, InMemoryRoster, RecordedMetrics};
use studio_ports::gpu::{GpuDevice, NodeName};
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

use crate::bookings::InMemoryBookings;

pub type TestResult = Result<(), Box<dyn Error>>;

pub const NAMESPACE: &str = "reva-finetune";
pub const SMALL_MODEL: &str = "Qwen/Qwen2.5-0.5B";
pub const STUDENT_MODEL: &str = "meta-llama/Llama-3.2-1B";
pub const LARGE_MODEL: &str = "meta-llama/Llama-3.1-8B";

const MONDAY_NINE_AM: i64 = 1_796_115_600;
pub const CONFIG: &str = r#"
    namespace = "reva-finetune"
    trainer_image = "registry.example.org/reva/trainer:2026.11"
    trainer_command = ["python", "-m", "reva_train"]
    artefact_root = "/artefacts/finetune/"
    memory_mib = 16384
    models = [
        { id = "Qwen/Qwen2.5-0.5B", label = "Qwen2.5 0.5B", parameters_millions = 494 },
        { id = "meta-llama/Llama-3.2-1B", label = "Llama 3.2 1B", parameters_millions = 1236 },
        { id = "meta-llama/Llama-3.1-8B", label = "Llama 3.1 8B", parameters_millions = 8030 },
    ]
"#;

pub const CLASS_CONFIG: &str = r#"
    namespace = "reva-finetune"
    trainer_image = "registry.example.org/reva/trainer:2026.11"
    trainer_command = ["python", "-m", "reva_train"]
    artefact_root = "/artefacts/finetune/"
    artefact_claim = "finetune-artefacts"
    memory_mib = 16384
    models = [
        { id = "Qwen/Qwen2.5-0.5B", label = "Qwen2.5 0.5B", parameters_millions = 494 },
        { id = "meta-llama/Llama-3.2-1B", label = "Llama 3.2 1B", parameters_millions = 1236 },
        { id = "meta-llama/Llama-3.1-8B", label = "Llama 3.1 8B", parameters_millions = 8030 },
    ]

    [student_pool]
    node = "worker-2"
    slice_resource = "nvidia.com/mig-1g.24gb"
    slices = 2
    slice_memory_gib = 24
    budget_gib = 22
    runs_per_slice = 4
    run_minutes = 30
    max_steps = 200
    daily_minutes = 90
    runner_command = ["python", "-m", "reva_train.pool"]
    runner_memory_mib = 65536
    dataset_max_kib = 256
    utc_offset = "+05:30"
    models = ["Qwen/Qwen2.5-0.5B"]
"#;

pub const AIDAPTIV_CONFIG: &str = r#"
    namespace = "reva-finetune"
    trainer_image = "registry.example.org/reva/trainer:2026.11"
    trainer_command = ["python", "-m", "reva_train"]
    artefact_root = "/artefacts/finetune/"
    artefact_claim = "finetune-artefacts"
    datasets_claim = "finetune-datasets"
    models_claim = "finetune-models"
    memory_mib = 16384
    models = [
        { id = "Qwen/Qwen2.5-0.5B", label = "Qwen2.5 0.5B", parameters_millions = 494 },
        { id = "meta-llama/Llama-3.1-8B", label = "Llama 3.1 8B", parameters_millions = 8030 },
    ]

    [aidaptiv]
    enabled = true
    image = "docker.io/library/aidaptiv-runtime:1"
    local_queue = "researcher-jobs"
    gpu_resource = "nvidia.com/mig-2g.48gb"
    node_selector = "reva.miphi.ai/workload=researcher"
    memory_mib = 131072
    max_hours = 48
    slice_memory_gib = 48
"#;

pub struct Lab {
    pub compute: Arc<InMemoryCompute>,
    pub space: Arc<InMemoryFinetune>,
    pub bookings: Arc<InMemoryBookings>,
    pub metrics: Arc<RecordedMetrics>,
    pub roster: Arc<InMemoryRoster>,
    pub library: Arc<InMemoryDatasets>,
    pub clock: Arc<ManualClock>,
    pub plugin: Arc<Finetune>,
    pub state: PluginState,
    told: Arc<Mutex<Vec<NotificationRequested>>>,
    app: Router,
    database: TestDb,
}

pub struct Person {
    pub caller: Caller,
}

pub struct Answer {
    pub status: StatusCode,
    pub body: Value,
}

pub fn settings(text: &str) -> Result<Settings, Box<dyn Error>> {
    let config: FinetuneConfig = toml::from_str(text)?;
    Ok(Settings::try_from(config)?)
}

pub async fn lab() -> Result<Lab, Box<dyn Error>> {
    lab_with(CONFIG).await
}

pub async fn lab_with(config: &str) -> Result<Lab, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
    ));
    let compute = Arc::new(InMemoryCompute::new([Namespace::new(NAMESPACE)?]));
    let bookings = Arc::new(InMemoryBookings::new());
    let metrics = Arc::new(RecordedMetrics::new());
    let roster = Arc::new(InMemoryRoster::new());
    let library = Arc::new(InMemoryDatasets::new());
    let space = Arc::new(InMemoryFinetune::new(FinetuneSettings {
        values: [(
            OFFLOAD_CLAIMS.to_owned(),
            "finetune-offload-slot-1..4".to_owned(),
        )]
        .into(),
        template: None,
    }));
    let plugin = Arc::new(Finetune::new(
        settings(config)?,
        compute.clone(),
        bookings.clone(),
        metrics.clone(),
        roster.clone(),
        library.clone(),
        Some(space.clone()),
    ));
    let shared_clock: Arc<dyn Clock> = clock.clone();
    let told: Arc<Mutex<Vec<NotificationRequested>>> = Arc::default();
    let state = PluginState::new(
        database.db().clone(),
        EventBus::new([listening(Arc::clone(&told))]),
        shared_clock,
    );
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
    let app = Router::new().nest("/api/finetune", routes.with_state(state.clone()));
    Ok(Lab {
        compute,
        space,
        bookings,
        metrics,
        roster,
        library,
        clock,
        plugin,
        state,
        told,
        app,
        database,
    })
}

fn listening(told: Arc<Mutex<Vec<NotificationRequested>>>) -> Subscription {
    Subscription::new(
        "tests.record_notifications",
        move |request: NotificationRequested, _state: PluginState| {
            let told = Arc::clone(&told);
            async move {
                told.lock()
                    .map_err(|error| error.to_string())?
                    .push(request);
                Ok::<(), String>(())
            }
        },
    )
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
    pub async fn told(&self) -> Result<Vec<NotificationRequested>, Box<dyn Error>> {
        for _ in 0..50 {
            if !self
                .told
                .lock()
                .map_err(|error| error.to_string())?
                .is_empty()
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        Ok(self.told.lock().map_err(|error| error.to_string())?.clone())
    }

    pub fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }

    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    pub async fn student(&self) -> Result<Person, Box<dyn Error>> {
        self.person("student", &[RUN]).await
    }

    pub async fn researcher(&self) -> Result<Person, Box<dyn Error>> {
        self.person("researcher", &[RUN, RUN_RESEARCH]).await
    }

    pub async fn admin(&self) -> Result<Person, Box<dyn Error>> {
        self.person("admin", &[RUN, INSPECT_JOBS]).await
    }

    pub async fn teacher(&self, batch: Uuid) -> Result<Person, Box<dyn Error>> {
        let mut person = self.person("teacher", &[RUN]).await?;
        person.caller = person
            .caller
            .clone()
            .granted_on(OPEN_LAB_WINDOW, Scope::Batch(batch));
        Ok(person)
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

    pub fn book(
        &self,
        holder: &Person,
        slice: Slice,
        from: Duration,
        until: Duration,
    ) -> Result<BookingId, Box<dyn Error>> {
        let id = BookingId::from_uuid(Uuid::now_v7());
        let now = self.now();
        self.bookings.insert(Booking {
            id,
            holder: holder.caller.user(),
            starts_at: now + from,
            ends_at: now + until,
            slice: slice.booked()?,
        });
        Ok(id)
    }

    pub fn book_now(&self, holder: &Person, slice: Slice) -> Result<BookingId, Box<dyn Error>> {
        self.book(holder, slice, Duration::minutes(-30), Duration::minutes(90))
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
            .uri(format!("/api/finetune{path}"))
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

    pub async fn start(&self, person: &Person, run: &Value) -> Result<Answer, Box<dyn Error>> {
        self.send(person, Method::POST, "/runs", Some(run)).await
    }

    pub async fn started(&self, person: &Person, run: &Value) -> Result<String, Box<dyn Error>> {
        let answer = self.start(person, run).await?;
        if answer.status != StatusCode::CREATED {
            return Err(format!(
                "starting the run answered {}: {}",
                answer.status, answer.body
            )
            .into());
        }
        Ok(answer.body["id"]
            .as_str()
            .ok_or("the started run has no id")?
            .to_owned())
    }

    pub async fn detail(&self, person: &Person, run: &str) -> Result<Answer, Box<dyn Error>> {
        self.send(person, Method::GET, &format!("/runs/{run}"), None)
            .await
    }

    pub async fn run_count(&self) -> Result<i64, Box<dyn Error>> {
        Ok(sqlx::query_scalar("SELECT count(*) FROM finetune_runs")
            .fetch_one(self.pool())
            .await?)
    }
}

#[derive(Clone, Copy)]
pub enum Slice {
    Share,
    WholeGpu,
}

impl Slice {
    pub fn device(self) -> Result<GpuDevice, Box<dyn Error>> {
        Ok(match self {
            Self::Share => GpuDevice::mig(NodeName::new("gpu-node-b")?, 1, 2),
            Self::WholeGpu => GpuDevice::whole(NodeName::new("gpu-node-a")?, 0),
        })
    }

    fn booked(self) -> Result<BookedSlice, Box<dyn Error>> {
        let (label, resource, memory) = match self {
            Self::Share => ("S3", "nvidia.com/mig-2g.24gb", 24),
            Self::WholeGpu => ("G1", "nvidia.com/gpu", 80),
        };
        Ok(BookedSlice {
            label: label.to_owned(),
            device: self.device()?,
            resource: ResourceName::new(resource)?,
            memory_gib: NonZeroU32::try_from(memory)?,
        })
    }
}

pub fn run_request(booking: BookingId, template: &str, model: &str) -> Value {
    serde_json::json!({
        "name": "headlines-lora-2",
        "booking_id": booking.as_uuid(),
        "template": template,
        "base_model": model,
        "dataset": "y3/amazon_reviews_polarity",
        "lora_rank": 16,
        "epochs": 3,
    })
}
