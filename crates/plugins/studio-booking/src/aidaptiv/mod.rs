pub(crate) mod store;

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_compute::finetune::{
    FinetuneSettings, FinetuneSpace, HOME_SIZE, HOME_STORAGE_CLASS, HomeClaim, IDLE_TIMEOUT,
    OffloadUse, Placeholders, SessionPod, home_claim, offload_use, pod_name, render,
};
use studio_compute::provider::ComputeError;
use studio_plugin::{Policy, PolicyField, UserId};
use time::OffsetDateTime;

use crate::deadline::answer;
use crate::desk::Desk;
use crate::domain::booking::Booking;
use crate::domain::names::{BookingId, Pool};
use crate::error::BookingError;

pub use store::AidaptivRow;

pub const SWITCH: PolicyField = PolicyField::flag(
    "booking.aidaptiv",
    "Researchers can book aiDAPTIV sessions",
    "Lets researchers with cluster access choose an aiDAPTIV fine-tuning session when they book a researcher GPU share. It also needs aiDAPTIV switched on in the server configuration file (ask IT to change it), which stays off until MiPhi agrees. Bookings already made still start when this is turned off.",
    false,
);

const DEFAULT_IDLE_SECONDS: u32 = 7200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookingKind {
    #[default]
    Gpu,
    Aidaptiv,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClusterAccount {
    pub rancher_user: String,
    pub username: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    NotResearcher,
    NoClusterAccess,
    Ready(ClusterAccount),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AccountError {
    #[error("cluster access could not be checked ({0}); try again in a minute")]
    Unavailable(String),
}

#[async_trait]
pub trait ClusterAccounts: Send + Sync {
    async fn standing(&self, holder: UserId) -> Result<Standing, AccountError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connect {
    pub host: String,
    pub port: u16,
}

impl Connect {
    pub fn command(&self, username: &str) -> String {
        format!("ssh -p {} {username}@{}", self.port, self.host)
    }
}

#[derive(Clone)]
pub struct Aidaptiv {
    pub space: Arc<dyn FinetuneSpace>,
    pub accounts: Arc<dyn ClusterAccounts>,
    pub connect: Connect,
}

#[derive(Debug, Serialize)]
pub struct AidaptivOffer {
    free: Option<usize>,
    total: Option<usize>,
    can_book: bool,
    note: Option<String>,
}

pub(crate) fn offered<'a>(desk: &'a Desk, policy: &Policy, pool: Pool) -> Option<&'a Aidaptiv> {
    (desk.settings.aidaptiv.enabled && policy.flag(&SWITCH) && pool == Pool::Researcher)
        .then_some(desk.aidaptiv.as_ref())
        .flatten()
}

pub(crate) async fn offer(
    desk: &Desk,
    policy: &Policy,
    holder: UserId,
    pool: Pool,
) -> Option<AidaptivOffer> {
    let aidaptiv = offered(desk, policy, pool)?;
    let standing = answer(
        aidaptiv.accounts.standing(holder),
        AccountError::Unavailable,
    )
    .await;
    let (can_book, account_note) = match standing {
        Ok(Standing::NotResearcher) => return None,
        Ok(Standing::Ready(_)) => (true, None),
        Ok(Standing::NoClusterAccess) => (
            false,
            Some("aiDAPTIV sessions need your own cluster account. Ask the AI Lab administrators to turn on cluster access for you on the People page.".to_owned()),
        ),
        Err(error) => {
            tracing::warn!(%error, "cluster access could not be checked for the aiDAPTIV offer");
            (
                false,
                Some("Your cluster access could not be checked just now. Reload the page in a minute.".to_owned()),
            )
        }
    };
    let usage = capacity(aidaptiv).await;
    let note = account_note.or_else(|| {
        usage
            .is_err()
            .then(|| "The number of free aiDAPTIV sessions could not be read just now.".to_owned())
    });
    let usage = usage.ok();
    Some(AidaptivOffer {
        free: usage.as_ref().map(OffloadUse::free),
        total: usage.as_ref().map(OffloadUse::total),
        can_book,
        note,
    })
}

async fn capacity(aidaptiv: &Aidaptiv) -> Result<OffloadUse, ComputeError> {
    let settings = answer(aidaptiv.space.settings(), ComputeError::Unavailable).await?;
    let pods = answer(aidaptiv.space.session_pods(), ComputeError::Unavailable).await?;
    Ok(offload_use(&settings.offload_slots(), &pods))
}

pub(crate) async fn account_for_booking(
    desk: &Desk,
    policy: &Policy,
    holder: UserId,
    pool: Pool,
) -> Result<ClusterAccount, BookingError> {
    let aidaptiv = offered(desk, policy, pool).ok_or(BookingError::AidaptivOff)?;
    match answer(
        aidaptiv.accounts.standing(holder),
        AccountError::Unavailable,
    )
    .await?
    {
        Standing::Ready(account) => Ok(account),
        Standing::NotResearcher => Err(BookingError::AidaptivOff),
        Standing::NoClusterAccess => Err(BookingError::NoClusterAccess),
    }
}

pub(crate) async fn start(
    desk: &Desk,
    db: &PgPool,
    booking: &Booking,
    row: &AidaptivRow,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    let started = launch(desk, row).await;
    match &started {
        Ok(slot) => store::mark_started(db, booking.id, slot.as_deref(), now).await?,
        Err(error) => store::note_problem(db, booking.id, &error.to_string(), now).await?,
    }
    started.map(|_| ())
}

async fn launch(desk: &Desk, row: &AidaptivRow) -> Result<Option<String>, BookingError> {
    let aidaptiv = desk.aidaptiv.as_ref().ok_or(BookingError::AidaptivOff)?;
    let space = aidaptiv.space.as_ref();
    let settings = answer(space.settings(), ComputeError::Unavailable).await?;
    let pods = answer(space.session_pods(), ComputeError::Unavailable).await?;
    if let Some(pod) = pods.iter().find(|pod| pod.name == row.pod_name) {
        return already_there(space, desk, row, pod).await;
    }
    let usage = offload_use(&settings.offload_slots(), &pods);
    let slot = usage
        .first_free()
        .ok_or(BookingError::AidaptivFull(usage.total()))?
        .to_owned();
    let home = home_claim(&row.rancher_user_id);
    let template = settings.template.as_deref().ok_or_else(|| {
        BookingError::AidaptivNotReady(
            "The aiDAPTIV session template is missing from the cluster. Ask the AI Lab administrators to check Fine-tuning sessions in the cluster console.".to_owned(),
        )
    })?;
    let manifest = render(
        template,
        &Placeholders {
            user_id: &row.cluster_username,
            home_claim: &home,
            offload_claim: &slot,
            idle_timeout_seconds: idle_seconds(&settings)?,
        },
    )
    .map_err(|error| {
        BookingError::AidaptivNotReady(format!(
            "The aiDAPTIV session could not be prepared: {error}. Ask the AI Lab administrators to check Fine-tuning sessions in the cluster console."
        ))
    })?;
    if !answer(space.has_claim(&home), ComputeError::Unavailable).await? {
        let claim = home_folder(&settings, home)?;
        answer(space.create_home(&claim), ComputeError::Unavailable).await?;
    }
    answer(
        space.start_pod(&row.pod_name, &manifest),
        ComputeError::Unavailable,
    )
    .await?;
    Ok(Some(slot))
}

async fn already_there(
    space: &dyn FinetuneSpace,
    desk: &Desk,
    row: &AidaptivRow,
    pod: &SessionPod,
) -> Result<Option<String>, BookingError> {
    if pod.stopping {
        return Err(BookingError::AidaptivNotReady(
            "Your previous aiDAPTIV session is still stopping. This one starts within a minute."
                .to_owned(),
        ));
    }
    if pod.finished {
        answer(
            space.stop_pod(&row.pod_name, desk.settings.aidaptiv.stop_grace),
            ComputeError::Unavailable,
        )
        .await?;
        return Err(BookingError::AidaptivNotReady(
            "Your previous aiDAPTIV session had ended and is being cleared away. This one starts within a minute.".to_owned(),
        ));
    }
    if row.started_at.is_none() {
        return Err(BookingError::AidaptivNotReady(format!(
            "You already have an aiDAPTIV session ({}) that was started outside this booking. Use that one, or ask the AI Lab administrators to stop it so this booking can start yours.",
            row.pod_name
        )));
    }
    Ok(row.offload_claim.clone())
}

fn home_folder(settings: &FinetuneSettings, name: String) -> Result<HomeClaim, BookingError> {
    let read = |key: &str| {
        settings.value(key).map(str::to_owned).ok_or_else(|| {
            BookingError::AidaptivNotReady(format!(
                "The fine-tuning settings have no {key}, so a home folder cannot be made. Ask the AI Lab administrators to set it in Fine-tuning sessions."
            ))
        })
    };
    Ok(HomeClaim {
        name,
        size: read(HOME_SIZE)?,
        storage_class: read(HOME_STORAGE_CLASS)?,
    })
}

fn idle_seconds(settings: &FinetuneSettings) -> Result<u32, BookingError> {
    settings
        .value(IDLE_TIMEOUT)
        .map_or(Ok(DEFAULT_IDLE_SECONDS), |value| {
            value.parse().map_err(|_| {
                BookingError::AidaptivNotReady(format!(
                    "The fine-tuning setting {IDLE_TIMEOUT} is {value:?}, which is not a whole number of seconds."
                ))
            })
        })
}

pub(crate) async fn stop(desk: &Desk, db: &PgPool, booking: BookingId, now: OffsetDateTime) {
    match store::row(db, booking).await {
        Ok(Some(row)) => {
            stop_row(desk, db, &row, now).await;
        }
        Ok(None) => {}
        Err(error) => {
            tracing::warn!(%booking, %error, "the aiDAPTIV record could not be read; the booking clock retries the stop");
        }
    }
}

async fn stop_row(desk: &Desk, db: &PgPool, row: &AidaptivRow, now: OffsetDateTime) -> bool {
    if row.started_at.is_none() || row.stopped_at.is_some() {
        return false;
    }
    let Some(aidaptiv) = desk.aidaptiv.as_ref() else {
        tracing::warn!(booking = %row.booking, pod = %row.pod_name, "aiDAPTIV is not set up here, so its session cannot be stopped; stop it in the cluster console");
        return false;
    };
    let stopped = answer(
        aidaptiv
            .space
            .stop_pod(&row.pod_name, desk.settings.aidaptiv.stop_grace),
        ComputeError::Unavailable,
    )
    .await;
    if let Err(error) = stopped {
        tracing::warn!(booking = %row.booking, pod = %row.pod_name, %error, "the aiDAPTIV session could not be stopped; the booking clock retries");
        return false;
    }
    match store::mark_stopped(db, row.booking, now).await {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(booking = %row.booking, %error, "the aiDAPTIV stop could not be recorded");
            false
        }
    }
}

pub(crate) async fn converge(
    desk: &Desk,
    db: &PgPool,
    now: OffsetDateTime,
) -> Result<usize, BookingError> {
    let mut stopped = 0;
    for row in store::ended_but_running(db).await? {
        if stop_row(desk, db, &row, now).await {
            stopped += 1;
        }
    }
    Ok(stopped)
}

pub(crate) fn connect_command(desk: &Desk, row: &AidaptivRow) -> Option<String> {
    let connect = &desk.aidaptiv.as_ref()?.connect;
    (row.started_at.is_some() && row.stopped_at.is_none())
        .then(|| connect.command(&row.cluster_username))
}

pub(crate) fn new_row(booking: BookingId, account: &ClusterAccount) -> AidaptivRow {
    AidaptivRow {
        booking,
        rancher_user_id: account.rancher_user.clone(),
        cluster_username: account.username.clone(),
        pod_name: pod_name(&account.username),
        offload_claim: None,
        started_at: None,
        stopped_at: None,
        problem: None,
    }
}
