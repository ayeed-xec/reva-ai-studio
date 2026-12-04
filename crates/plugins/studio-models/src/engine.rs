use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::num::NonZeroU32;
use std::time::Duration;

use sqlx::PgPool;
use studio_auth::secret::SecretString;
use studio_compute::labels::Labels;
use studio_compute::names::{LabelKey, LabelValue, Namespace, WorkloadName};
use studio_compute::workload::{ClaimMount, GpuRequest, WorkloadKind, WorkloadPhase, WorkloadSpec};
use studio_plugin::{Caller, PluginState};
use studio_ports::value::InvalidValue;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::booking::Booking;
use crate::domain::{self, EngineState, ModelState};
use crate::error::ModelsError;
use crate::files::shelf::Shelf;
use crate::service::{self, Desk, within};
use crate::store::{self, EngineChange, EngineRow, EntryRow};
use crate::view::EngineView;

const BOOKING_LABEL: &str = "studio.reva.edu.in/booking";
const USER_LABEL: &str = "studio.reva.edu.in/user";
const ENGINE_LABEL: &str = "studio.reva.edu.in/private-model";
const WORKLOAD_PREFIX: &str = "private-model-";
const MODEL_MOUNT: &str = "/model";
const STOP_GRACE: Duration = Duration::from_secs(30);

pub(crate) fn key_name(engine: Uuid) -> String {
    format!("models.engine.{}", engine.simple())
}

fn workload_name(engine: Uuid) -> Result<WorkloadName, InvalidValue> {
    WorkloadName::new(format!("{WORKLOAD_PREFIX}{}", engine.simple()))
}

fn random_key() -> Result<String, getrandom::Error> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)?;
    Ok(bytes
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        }))
}

pub(crate) fn view(engine: &EngineRow) -> EngineView {
    EngineView {
        id: engine.id,
        model_id: engine.model_id,
        booking_id: engine.booking_id,
        slice: engine.slice.clone(),
        state: engine.state,
        problem: engine.problem.clone(),
        served_name: engine.served_name.clone(),
        started_at: engine.started_at,
        ends_at: engine.ends_at,
    }
}

pub(crate) struct Plan<'a> {
    pub(crate) engine: Uuid,
    pub(crate) entry: &'a EntryRow,
    pub(crate) booking: &'a Booking,
    pub(crate) served_name: &'a str,
    pub(crate) key: &'a str,
    pub(crate) now: OffsetDateTime,
}

pub(crate) fn spec(desk: &Desk, plan: &Plan<'_>) -> Result<WorkloadSpec, InvalidValue> {
    let settings = &desk.settings;
    let label = |key: &str, value: String| Ok((LabelKey::new(key)?, LabelValue::new(value)?));
    let labels = [
        label(BOOKING_LABEL, plan.booking.id.to_string())?,
        label(USER_LABEL, plan.entry.owner_id.to_string())?,
        label(ENGINE_LABEL, plan.engine.to_string())?,
    ]
    .into_iter()
    .fold(Labels::new(), |labels, (key, value)| {
        labels.with(key, value)
    });
    let mut command = settings.engine_command.clone();
    command.extend([
        MODEL_MOUNT.to_owned(),
        "--served-model-name".to_owned(),
        plan.served_name.to_owned(),
        "--host".to_owned(),
        "0.0.0.0".to_owned(),
        "--port".to_owned(),
        settings.engine_port.to_string(),
    ]);
    let left = (plan.booking.ends_at - plan.now).whole_seconds();
    Ok(WorkloadSpec {
        namespace: settings.namespace.clone(),
        name: workload_name(plan.engine)?,
        kind: WorkloadKind::Session,
        image: settings.engine_image.clone(),
        command,
        labels,
        gpu: Some(GpuRequest {
            resource: plan.booking.resource.clone(),
            count: NonZeroU32::MIN,
        }),
        pinned_node: Some(plan.booking.node.clone()),
        memory_mib: settings.engine_memory_mib,
        env: BTreeMap::from([("VLLM_API_KEY".to_owned(), plan.key.to_owned())]),
        volumes: vec![ClaimMount {
            claim: settings.claim.clone(),
            mount_path: MODEL_MOUNT.to_owned(),
            sub_path: Some(Shelf::sub_path(plan.entry.owner_id, plan.entry.id)),
            read_only: true,
        }],
        deadline: Some(Duration::from_secs(u64::try_from(left).unwrap_or(0))),
    })
}

async fn admitted(
    desk: &Desk,
    caller: &Caller,
    entry: &EntryRow,
    booking: Uuid,
    now: OffsetDateTime,
) -> Result<Booking, ModelsError> {
    let booking = within(desk.bookings.booking(booking))
        .await?
        .filter(|booking| booking.held_by(caller.user(), now))
        .ok_or_else(|| {
            ModelsError::Refused(
                "That booking is not yours or is not running now. Start the model during your booking."
                    .to_owned(),
            )
        })?;
    let needs = entry
        .gpu_gib
        .and_then(|gib| u32::try_from(gib).ok())
        .unwrap_or(0);
    if needs > booking.memory_gib.get() {
        return Err(ModelsError::Refused(format!(
            "The model needs about {needs} GB of GPU memory and {} has {} GB. Choose a smaller model or a larger share.",
            booking.slice, booking.memory_gib
        )));
    }
    Ok(booking)
}

pub(crate) async fn start(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    model: Uuid,
    booking: Uuid,
) -> Result<Uuid, ModelsError> {
    let entry = service::owned(state, caller, model).await?;
    if entry.state != ModelState::Ready {
        return Err(ModelsError::Refused(
            "The model is not ready yet. Wait until its files are in and checked.".to_owned(),
        ));
    }
    let now = state.clock.now();
    let booking = admitted(desk, caller, &entry, booking, now).await?;
    let pool = state.db.pool();
    let live = observed_of(pool, desk, entry.owner_id, now).await?;
    if live
        .iter()
        .any(|engine| engine.model_id == entry.id && engine.state.live())
    {
        return Err(ModelsError::Refused(
            "This model is already running. Stop it before starting it again.".to_owned(),
        ));
    }
    if live
        .iter()
        .any(|engine| engine.booking_id == booking.id && engine.state.live())
    {
        return Err(ModelsError::Refused(
            "Your booking is already running another model. Stop that one first.".to_owned(),
        ));
    }
    let engine = Uuid::now_v7();
    let key = random_key()?;
    let served_name = domain::private_name(&entry.slug);
    let spec = spec(
        desk,
        &Plan {
            engine,
            entry: &entry,
            booking: &booking,
            served_name: &served_name,
            key: &key,
            now,
        },
    )
    .map_err(|error| ModelsError::Invalid(error.to_string()))?;
    within(desk.secrets.write(
        &key_name(engine),
        &SecretString::new(key),
        studio_auth::user::UserId::from_uuid(caller.user().as_uuid()),
        now,
    ))
    .await?;
    within(desk.bookings.close_session(booking.id)).await?;
    within(desk.compute.create_workload(&spec)).await?;
    let row = EngineRow {
        id: engine,
        model_id: entry.id,
        owner_id: entry.owner_id,
        booking_id: booking.id,
        slice: booking.slice.clone(),
        namespace: spec.namespace.to_string(),
        workload: spec.name.to_string(),
        served_name,
        state: EngineState::Starting,
        address: None,
        problem: None,
        started_at: now,
        ends_at: booking.ends_at,
        stopped_at: None,
    };
    if let Err(error) = store::insert_engine(pool, &row).await {
        remove(desk, &row).await;
        return Err(
            if store::violates(&error, store::ONE_LIVE_PER_BOOKING)
                || store::violates(&error, store::ONE_LIVE_PER_MODEL)
            {
                ModelsError::Refused(
                    "Something else is already running on this booking. Stop it first.".to_owned(),
                )
            } else {
                error.into()
            },
        );
    }
    service::record(
        state,
        entry.id,
        None,
        Some(entry.owner_id),
        "started",
        &format!(
            "Started the model on {} until the booking ends.",
            booking.slice
        ),
    )
    .await?;
    Ok(engine)
}

async fn remove(desk: &Desk, engine: &EngineRow) {
    if let (Ok(namespace), Ok(name)) = (
        Namespace::new(engine.namespace.clone()),
        WorkloadName::new(engine.workload.clone()),
    ) && let Err(error) =
        within(desk.compute.delete_workload(&namespace, &name, STOP_GRACE)).await
    {
        tracing::warn!(%error, engine = %engine.id, "a private model engine could not be removed");
    }
    if let Err(error) = within(desk.secrets.delete(&key_name(engine.id))).await {
        tracing::warn!(%error, engine = %engine.id, "a private model key could not be removed");
    }
}

async fn finish(
    pool: &PgPool,
    desk: &Desk,
    engine: &EngineRow,
    state: EngineState,
    problem: Option<&str>,
    now: OffsetDateTime,
) -> Result<EngineRow, ModelsError> {
    remove(desk, engine).await;
    store::change_engine(
        pool,
        engine.id,
        engine.state,
        &EngineChange {
            state,
            address: None,
            problem,
            stopped_at: Some(now),
        },
    )
    .await?;
    Ok(EngineRow {
        state,
        address: None,
        problem: problem.map(str::to_owned),
        stopped_at: Some(now),
        ..engine.clone()
    })
}

pub(crate) async fn observe(
    pool: &PgPool,
    desk: &Desk,
    engine: EngineRow,
    now: OffsetDateTime,
) -> Result<EngineRow, ModelsError> {
    if !engine.state.live() {
        return Ok(engine);
    }
    if now >= engine.ends_at {
        return finish(pool, desk, &engine, EngineState::Stopped, None, now).await;
    }
    let (Ok(namespace), Ok(name)) = (
        Namespace::new(engine.namespace.clone()),
        WorkloadName::new(engine.workload.clone()),
    ) else {
        return finish(
            pool,
            desk,
            &engine,
            EngineState::Failed,
            Some("The engine's name is not readable."),
            now,
        )
        .await;
    };
    let workload = within(desk.compute.workload(&namespace, &name)).await?;
    let (next, address, problem) = match workload {
        None => (
            EngineState::Failed,
            None,
            Some("The engine stopped on the cluster.".to_owned()),
        ),
        Some(workload) => match workload.phase {
            WorkloadPhase::Pending => (EngineState::Starting, None, None),
            WorkloadPhase::Running => match workload.address {
                Some(address) => (EngineState::Running, Some(address), None),
                None => (EngineState::Starting, None, None),
            },
            WorkloadPhase::Succeeded | WorkloadPhase::Terminating => {
                (EngineState::Stopped, None, None)
            }
            WorkloadPhase::Failed(reason) => (
                EngineState::Failed,
                None,
                Some(format!("The engine stopped: {reason}")),
            ),
        },
    };
    if !next.live() {
        return finish(pool, desk, &engine, next, problem.as_deref(), now).await;
    }
    if next == engine.state && address == engine.address {
        return Ok(engine);
    }
    store::change_engine(
        pool,
        engine.id,
        engine.state,
        &EngineChange {
            state: next,
            address: address.as_deref(),
            problem: None,
            stopped_at: None,
        },
    )
    .await?;
    Ok(EngineRow {
        state: next,
        address,
        ..engine
    })
}

pub(crate) async fn observed_of(
    pool: &PgPool,
    desk: &Desk,
    owner: Uuid,
    now: OffsetDateTime,
) -> Result<Vec<EngineRow>, ModelsError> {
    let mut observed = Vec::new();
    for engine in store::live_engines_of(pool, owner).await? {
        observed.push(observe(pool, desk, engine, now).await?);
    }
    Ok(observed)
}

pub(crate) async fn stop(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    engine: Uuid,
) -> Result<(), ModelsError> {
    let row = store::engine(state.db.pool(), engine)
        .await?
        .filter(|row| row.owner_id == caller.user().as_uuid())
        .ok_or(ModelsError::NotFound)?;
    if !row.state.live() {
        return Ok(());
    }
    finish(
        state.db.pool(),
        desk,
        &row,
        EngineState::Stopped,
        None,
        state.clock.now(),
    )
    .await?;
    service::record(
        state,
        row.model_id,
        None,
        Some(row.owner_id),
        "stopped",
        "Stopped the model.",
    )
    .await
}

pub(crate) async fn stop_model(
    state: &PluginState,
    desk: &Desk,
    model: Uuid,
) -> Result<(), ModelsError> {
    if let Some(row) = store::live_engine_of_model(state.db.pool(), model).await? {
        finish(
            state.db.pool(),
            desk,
            &row,
            EngineState::Stopped,
            None,
            state.clock.now(),
        )
        .await?;
    }
    Ok(())
}
