use std::error::Error;
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::{Extension, Router};
use serde_json::Value;
use sqlx::PgPool;
use studio_booking::aidaptiv::{self, Aidaptiv, Connect};
use studio_booking::desk::Desk;
use studio_booking::domain::names::{BookingId, Minutes, Pool};
use studio_booking::reconcile::{self, LastCheck};
use studio_booking::settings::{
    AidaptivConfig, BookingConfig, CardConfig, GridConfig, SessionConfig, Settings, SliceConfig,
};
use studio_booking::{BOOK_RESEARCHER_SLICE, Booking, MANAGE};
use studio_compute::fakes::{InMemoryCards, InMemoryCompute, InMemoryFinetune};
use studio_compute::finetune::FinetuneSettings;
use studio_compute::names::{Namespace, ResourceName};
use studio_compute::node::{GpuNode, GpuResource};
use studio_compute::workload::WorkloadPhase;
use studio_db::TestDb;
use studio_plugin::events::NotificationRequested;
use studio_plugin::{
    Caller, Clock, EventBus, Features, ManualClock, Plugin, PluginState, Subscription, UserId,
};
use studio_ports::fakes::RecordedMetrics;
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::metrics::{ClusterSnapshot, GpuUnit, PodName, Reading};
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};
use tower::ServiceExt;
use uuid::Uuid;

use crate::accounts::FixedAccounts;
use crate::grants::InMemoryGrants;

pub type TestResult = Result<(), Box<dyn Error>>;

pub const SESSIONS: &str = "reva-finetune";
pub const STUDENT_RESOURCE: &str = "nvidia.com/mig-1g.24gb";
pub const RESEARCH_RESOURCE: &str = "nvidia.com/mig-2g.48gb";
pub const STUDENT_NODE: &str = "worker-2";
pub const RESEARCH_NODE: &str = "worker-1";
pub const TEN_HOURS: Minutes = Minutes::new(600);
pub const SESSION_TEMPLATE: &str = "apiVersion: v1\nkind: Pod\nmetadata:\n  name: aidaptiv-${USER_ID}\n  namespace: reva-finetune\nspec:\n  activeDeadlineSeconds: ${IDLE_TIMEOUT_SECONDS}\n  volumes:\n  - name: home\n    persistentVolumeClaim:\n      claimName: ${HOME_CLAIM}\n  - name: offload\n    persistentVolumeClaim:\n      claimName: ${OFFLOAD_CLAIM}\n";

pub struct FineTuning {
    pub space: Arc<InMemoryFinetune>,
    pub accounts: Arc<FixedAccounts>,
}

pub struct Studio {
    pub db: TestDb,
    pub settings: Settings,
    pub compute: Arc<InMemoryCompute>,
    pub metrics: Arc<RecordedMetrics>,
    pub grants: Arc<InMemoryGrants>,
    pub clock: Arc<ManualClock>,
    pub last_check: Arc<LastCheck>,
    pub features: Features,
    pub fine_tuning: Option<FineTuning>,
    pub told: Arc<Mutex<Vec<NotificationRequested>>>,
    pub cards: Option<Arc<InMemoryCards>>,
}

impl Studio {
    pub async fn with_aidaptiv() -> Result<Self, Box<dyn Error>> {
        let mut booking = config(&["S3"]);
        booking.aidaptiv.enabled = true;
        let mut studio = Self::build(booking, 1).await?;
        studio.features.set(&aidaptiv::SWITCH, &Value::Bool(true))?;
        studio.fine_tuning = Some(FineTuning {
            space: Arc::new(InMemoryFinetune::new(finetune_settings())),
            accounts: Arc::new(FixedAccounts::default()),
        });
        Ok(studio)
    }

    pub fn space(&self) -> Result<&InMemoryFinetune, Box<dyn Error>> {
        Ok(&self
            .fine_tuning
            .as_ref()
            .ok_or("aiDAPTIV is not set up")?
            .space)
    }

    pub fn accounts(&self) -> Result<&FixedAccounts, Box<dyn Error>> {
        Ok(&self
            .fine_tuning
            .as_ref()
            .ok_or("aiDAPTIV is not set up")?
            .accounts)
    }

    pub async fn with_cards() -> Result<Self, Box<dyn Error>> {
        let mut booking = config(&["S3"]);
        booking.cards = vec![
            card("A", STUDENT_NODE, 0, "student-llm", "none", false, false),
            card(
                "D",
                RESEARCH_NODE,
                1,
                "student-llm4",
                "4g.96gb",
                true,
                false,
            ),
            card(
                "C",
                RESEARCH_NODE,
                0,
                "student-llm3",
                "4g.96gb",
                true,
                false,
            ),
            card("B", STUDENT_NODE, 1, "student-llm2", "none", true, true),
        ];
        let mut studio = Self::build(booking, 1).await?;
        studio.cards = Some(Arc::new(InMemoryCards::new()));
        studio.engines_on(&[
            (STUDENT_NODE, 0, "student-llm"),
            (STUDENT_NODE, 1, "student-llm2"),
            (RESEARCH_NODE, 0, "student-llm3"),
            (RESEARCH_NODE, 1, "student-llm4"),
        ])?;
        Ok(studio)
    }

    pub fn engines_on(&self, engines: &[(&str, u32, &str)]) -> Result<(), Box<dyn Error>> {
        let gpus = engines
            .iter()
            .map(|(node, gpu, engine)| {
                Ok(GpuUnit {
                    device: GpuDevice::mig(NodeName::new(*node)?, *gpu, 1),
                    product: None,
                    profile: None,
                    memory_used_bytes: Reading::NoData,
                    memory_free_bytes: Reading::NoData,
                    memory_reserved_bytes: Reading::NoData,
                    activity_percent: Reading::NoData,
                    temperature_celsius: Reading::NoData,
                    power_watts: Reading::NoData,
                    holders: vec![PodName {
                        namespace: "reva-inference".to_owned(),
                        pod: format!("{engine}-7d9f8-abcde"),
                        container: None,
                    }],
                })
            })
            .collect::<Result<_, Box<dyn Error>>>()?;
        self.metrics.record_cluster(ClusterSnapshot {
            gpus,
            ..ClusterSnapshot::default()
        });
        Ok(())
    }

    pub fn card_ops(&self) -> Result<&InMemoryCards, Box<dyn Error>> {
        Ok(self.cards.as_deref().ok_or("cards are not set up")?)
    }

    pub async fn with_student_slices(slices: &[&str]) -> Result<Self, Box<dyn Error>> {
        let advertised = u32::try_from(slices.len())?;
        Self::new(slices, advertised).await
    }

    pub async fn with_three_hour_research_slots(
        student_slices: &[&str],
    ) -> Result<Self, Box<dyn Error>> {
        let advertised = u32::try_from(student_slices.len())?;
        let mut booking = config(student_slices);
        booking.researcher.slot_hours = NonZeroU8::MIN.saturating_add(2);
        Self::build(booking, advertised).await
    }

    pub async fn reconciling_also(namespace: &str) -> Result<Self, Box<dyn Error>> {
        let mut booking = config(&["S3"]);
        booking.reconcile_namespaces.push(namespace.to_owned());
        Self::build(booking, 1).await
    }

    pub async fn new(student_slices: &[&str], advertised: u32) -> Result<Self, Box<dyn Error>> {
        Self::build(config(student_slices), advertised).await
    }

    async fn build(booking: BookingConfig, advertised: u32) -> Result<Self, Box<dyn Error>> {
        let settings = Settings::try_from(booking)?;
        let compute = InMemoryCompute::new([Namespace::new(SESSIONS)?])
            .with_node(node(
                STUDENT_NODE,
                &[("nvidia.com/gpu", 1), (STUDENT_RESOURCE, advertised)],
            )?)
            .with_node(node(RESEARCH_NODE, &[(RESEARCH_RESOURCE, 4)])?);
        compute.start_new_workloads_as(WorkloadPhase::Running);
        let studio = Self {
            db: TestDb::new().await?,
            settings,
            compute: Arc::new(compute),
            metrics: Arc::new(RecordedMetrics::new()),
            grants: Arc::new(InMemoryGrants::default()),
            clock: Arc::new(ManualClock::starting_at(at(9, 0))),
            last_check: Arc::new(LastCheck::default()),
            features: Features::new(),
            fine_tuning: None,
            told: Arc::default(),
            cards: None,
        };
        reconcile::seed_slices(&studio.desk(), studio.pool(), studio.now()).await?;
        Ok(studio)
    }

    pub fn desk(&self) -> Desk {
        Desk {
            settings: self.settings.clone(),
            compute: Arc::clone(&self.compute) as _,
            metrics: Arc::clone(&self.metrics) as _,
            grants: Arc::clone(&self.grants) as _,
            last_check: Arc::clone(&self.last_check),
            aidaptiv: self.fine_tuning.as_ref().map(|fine_tuning| Aidaptiv {
                space: Arc::clone(&fine_tuning.space) as _,
                accounts: Arc::clone(&fine_tuning.accounts) as _,
                connect: Connect {
                    host: "10.37.0.16".to_owned(),
                    port: 32222,
                },
            }),
            cards: self.cards.as_ref().map(|cards| Arc::clone(cards) as _),
            finetune: Namespace::new(SESSIONS).ok(),
        }
    }

    pub fn pool(&self) -> &PgPool {
        self.db.db().pool()
    }

    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    pub fn move_to(&self, moment: OffsetDateTime) {
        self.clock.advance(moment - self.clock.now());
    }

    pub fn plugin_state(&self) -> PluginState {
        PluginState::new(
            self.db.db().clone(),
            EventBus::new([self.listening()]),
            Arc::clone(&self.clock) as Arc<dyn Clock>,
        )
        .with_features(self.features.clone())
    }

    fn listening(&self) -> Subscription {
        let told = Arc::clone(&self.told);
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
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok(self.told.lock().map_err(|error| error.to_string())?.clone())
    }

    pub async fn person(&self, name: &str, pool: Pool) -> Result<UserId, Box<dyn Error>> {
        self.person_with_hours(name, pool, TEN_HOURS).await
    }

    pub async fn person_with_hours(
        &self,
        name: &str,
        pool: Pool,
        granted: Minutes,
    ) -> Result<UserId, Box<dyn Error>> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, $2)")
            .bind(id)
            .bind(name)
            .execute(self.pool())
            .await?;
        let user = UserId::from_uuid(id);
        self.grants.grant(user, pool, granted);
        Ok(user)
    }

    pub async fn state_of(&self, booking: BookingId) -> Result<String, Box<dyn Error>> {
        Ok(
            sqlx::query_scalar("SELECT state::text FROM booking_bookings WHERE id = $1")
                .bind(booking.as_uuid())
                .fetch_one(self.pool())
                .await?,
        )
    }

    pub async fn send(
        &self,
        caller: &Caller,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<(StatusCode, Value), Box<dyn Error>> {
        let mut router = Router::new();
        for route in Booking::new(self.desk()).routes() {
            let path = route.path();
            router = router.route(path, route.into_handler());
        }
        let router = router
            .layer(Extension(caller.clone()))
            .with_state(self.plugin_state());
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))?;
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

pub fn researcher(user: UserId) -> Caller {
    Caller::new(user, [BOOK_RESEARCHER_SLICE])
}

pub fn admin(user: UserId) -> Caller {
    Caller::new(user, [MANAGE])
}

pub fn at(hour: u8, minute: u8) -> OffsetDateTime {
    on(3, hour, minute)
}

pub fn on(day: u8, hour: u8, minute: u8) -> OffsetDateTime {
    let date = Date::from_calendar_date(2026, Month::December, day).unwrap_or(Date::MIN);
    let time = Time::from_hms(hour, minute, 0).unwrap_or(Time::MIDNIGHT);
    PrimitiveDateTime::new(date, time).assume_offset(india())
}

fn india() -> UtcOffset {
    UtcOffset::from_hms(5, 30, 0).unwrap_or(UtcOffset::UTC)
}

fn node(name: &str, resources: &[(&str, u32)]) -> Result<GpuNode, Box<dyn Error>> {
    Ok(GpuNode {
        name: NodeName::new(name)?,
        schedulable: true,
        gpus: resources
            .iter()
            .map(|&(resource, count)| {
                Ok(GpuResource {
                    resource: ResourceName::new(resource)?,
                    capacity: count,
                    allocatable: count,
                    in_use: 0,
                })
            })
            .collect::<Result<_, Box<dyn Error>>>()?,
    })
}

fn config(student_slices: &[&str]) -> BookingConfig {
    let mut slices = vec![SliceConfig {
        id: "T0".to_owned(),
        node: STUDENT_NODE.to_owned(),
        gpu: 0,
        mig_instance: None,
        size_gb: NonZeroU16::MIN.saturating_add(95),
        pool: Pool::Student,
        resource: "nvidia.com/gpu".to_owned(),
        purpose: "Teaching model".to_owned(),
        bookable: false,
    }];
    slices.extend(
        student_slices
            .iter()
            .zip(1_u8..)
            .map(|(id, instance)| bookable(id, Pool::Student, instance)),
    );
    slices.extend(
        ["R1", "R2"]
            .iter()
            .zip(1_u8..)
            .map(|(id, instance)| bookable(id, Pool::Researcher, instance)),
    );
    BookingConfig {
        utc_offset: "+05:30".to_owned(),
        days_ahead: NonZeroU8::MIN.saturating_add(2),
        student: Some(GridConfig {
            opens_hour: 8,
            closes_hour: 22,
            slot_hours: NonZeroU8::MIN.saturating_add(1),
        }),
        researcher: GridConfig {
            opens_hour: 8,
            closes_hour: 20,
            slot_hours: NonZeroU8::MIN.saturating_add(3),
        },
        slices,
        sessions: SessionConfig {
            namespace: SESSIONS.to_owned(),
            image: "registry.example.org/reva/gpu-session:1".to_owned(),
            command: vec!["start-session".to_owned()],
            memory_mib: NonZeroU32::MIN.saturating_add(16_383),
            stop_grace_seconds: 120,
        },
        reconcile_namespaces: vec![SESSIONS.to_owned()],
        aidaptiv: AidaptivConfig::default(),
        cards: Vec::new(),
    }
}

fn card(
    id: &str,
    node: &str,
    gpu: u8,
    engine: &str,
    serving_layout: &str,
    lendable: bool,
    lab: bool,
) -> CardConfig {
    CardConfig {
        id: id.to_owned(),
        node: node.to_owned(),
        gpu,
        engine: engine.to_owned(),
        serving_layout: serving_layout.to_owned(),
        lendable,
        lab,
    }
}

fn finetune_settings() -> FinetuneSettings {
    FinetuneSettings {
        values: [
            ("offload_claims", "finetune-offload-slot-1..4"),
            ("home_size", "50Gi"),
            ("home_storage_class", "longhorn"),
            ("idle_timeout_seconds", "7200"),
            ("preempt_inference", "false"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect(),
        template: Some(SESSION_TEMPLATE.to_owned()),
    }
}

fn bookable(id: &str, pool: Pool, instance: u8) -> SliceConfig {
    let (node, gpu, size_gb, resource, purpose) = match pool {
        Pool::Student => (STUDENT_NODE, 1, 24, STUDENT_RESOURCE, "Student bookings"),
        Pool::Researcher => (
            RESEARCH_NODE,
            0,
            48,
            RESEARCH_RESOURCE,
            "Researcher sessions",
        ),
    };
    SliceConfig {
        id: id.to_owned(),
        node: node.to_owned(),
        gpu,
        mig_instance: Some(instance),
        size_gb: NonZeroU16::MIN.saturating_add(size_gb - 1),
        pool,
        resource: resource.to_owned(),
        purpose: purpose.to_owned(),
        bookable: true,
    }
}
