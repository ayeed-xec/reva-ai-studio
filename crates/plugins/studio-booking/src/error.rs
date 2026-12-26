use axum::http::StatusCode;
use studio_auth::error::AuthError;
use studio_compute::provider::ComputeError;
use studio_plugin::{InvalidIdempotencyKey, JobQueueError, Problem};
use studio_ports::metrics::MetricsError;

use crate::aidaptiv::AccountError;
use crate::domain::lifecycle::Rejected;
use crate::domain::names::{BookingId, Minutes, Pool};
use crate::domain::slot::SlotRefusal;
use crate::grants::GrantError;

#[derive(Debug, thiserror::Error)]
pub enum BookingError {
    #[error("{0}")]
    Slot(#[from] SlotRefusal),
    #[error(
        "Every {} GPU share is booked at that time. Pick another booking time, or join the waiting list to get a booking if someone cancels.",
        .0.noun()
    )]
    NoFreeSlice(Pool),
    #[error(
        "Every GPU share on {node} that bookings can use is taken at that time; {held_elsewhere} are held by work outside bookings. Pick another booking time."
    )]
    SharesInUse { node: String, held_elsewhere: u32 },
    #[error(
        "No GPU share is free on {node} right now, because work outside bookings is using it. You have not been charged. Try checking in again in a few minutes, while check-in is open."
    )]
    CheckInBlocked { node: String },
    #[error(
        "You already have an upcoming booking or a place on the waiting list. Cancel it before booking again."
    )]
    AlreadyWaiting,
    #[error(
        "You have {remaining} of GPU time left and this needs {needed}. Ask your faculty member or the AI Lab administrators for more hours."
    )]
    NotEnoughHours { needed: Minutes, remaining: Minutes },
    #[error("You have no booking with that id. Refresh the page to see your current bookings.")]
    NotFound(BookingId),
    #[error("This booking cannot change that way: {0}.")]
    Rejected(#[from] Rejected),
    #[error("{0}")]
    Grants(#[from] GrantError),
    #[error("{0}")]
    Compute(#[from] ComputeError),
    #[error("{0}")]
    Metrics(#[from] MetricsError),
    #[error("The lending record could not be written ({0}). Try again in a minute.")]
    Audit(#[from] studio_db::DbError),
    #[error("The booking records could not be read or written ({0}). Try again in a minute.")]
    Database(#[from] sqlx::Error),
    #[error("Booking {booking} is stored with {detail}; report this to the REVA AI Studio team.")]
    Corrupt {
        booking: BookingId,
        detail: &'static str,
    },
    #[error("Slice {0:?} is stored with an invalid id; report this to the REVA AI Studio team.")]
    CorruptSlice(String),
    #[error(
        "Booking {0} is on a slice that is no longer configured, so its session cannot start. Ask the AI Lab administrators to check the GPU shares in the server configuration file (IT can change it)."
    )]
    UnknownSlice(BookingId),
    #[error("The people directory could not be read ({0}). Try again in a minute.")]
    People(#[from] AuthError),
    #[error("The request could not be queued ({0}). Try again in a minute.")]
    Queue(#[from] JobQueueError),
    #[error("The request could not be queued ({0}).")]
    QueueKey(#[from] InvalidIdempotencyKey),
    #[error("aiDAPTIV sessions are not open for booking. Book an ordinary GPU session instead.")]
    AidaptivOff,
    #[error(
        "aiDAPTIV sessions need your own cluster account. Ask the AI Lab administrators to turn on cluster access for you on the People page."
    )]
    NoClusterAccess,
    #[error(
        "All {0} aiDAPTIV sessions are in use. Yours starts as soon as one ends, while your booking lasts."
    )]
    AidaptivFull(usize),
    #[error("{0}")]
    AidaptivNotReady(String),
    #[error("Your {0}")]
    Accounts(#[from] AccountError),
    #[error(
        "GPU cards are not lent on this studio. Ask the AI Lab administrators to set up card lending."
    )]
    CardsOff,
    #[error("{0} GB is not a size a GPU card is split into. Pick 24, 48 or 96 GB.")]
    NoSuchSize(u16),
    #[error(
        "A booking must start in the future, end after it starts, and end within the days open for booking."
    )]
    CardSlot,
    #[error("{0}")]
    CardTaken(String),
}

impl From<BookingError> for Problem {
    fn from(error: BookingError) -> Self {
        let (status, code) = match &error {
            BookingError::Slot(_) | BookingError::CardSlot => {
                (StatusCode::UNPROCESSABLE_ENTITY, "slot_not_bookable")
            }
            BookingError::NoFreeSlice(_) => (StatusCode::CONFLICT, "slot_full"),
            BookingError::AlreadyWaiting => (StatusCode::CONFLICT, "already_waiting"),
            BookingError::SharesInUse { .. } => (StatusCode::CONFLICT, "shares_in_use"),
            BookingError::CheckInBlocked { .. } => (StatusCode::CONFLICT, "no_free_share"),
            BookingError::NotEnoughHours { .. } => {
                (StatusCode::UNPROCESSABLE_ENTITY, "not_enough_hours")
            }
            BookingError::NotFound(_) => (StatusCode::NOT_FOUND, "booking_not_found"),
            BookingError::Rejected(_) => (StatusCode::CONFLICT, "transition_refused"),
            BookingError::Grants(_) => (StatusCode::SERVICE_UNAVAILABLE, "balance_unavailable"),
            BookingError::Compute(_) => (StatusCode::BAD_GATEWAY, "cluster_unavailable"),
            BookingError::Metrics(_) => (StatusCode::BAD_GATEWAY, "metrics_unavailable"),
            BookingError::AidaptivOff => (StatusCode::FORBIDDEN, "aidaptiv_off"),
            BookingError::NoClusterAccess => (StatusCode::FORBIDDEN, "no_cluster_access"),
            BookingError::AidaptivFull(_) => (StatusCode::CONFLICT, "aidaptiv_full"),
            BookingError::AidaptivNotReady(_) => (StatusCode::CONFLICT, "aidaptiv_not_ready"),
            BookingError::Accounts(_) => (StatusCode::SERVICE_UNAVAILABLE, "accounts_unavailable"),
            BookingError::CardsOff => (StatusCode::NOT_FOUND, "cards_not_lent"),
            BookingError::NoSuchSize(_) => (StatusCode::UNPROCESSABLE_ENTITY, "no_such_size"),
            BookingError::CardTaken(_) => (StatusCode::CONFLICT, "size_unavailable"),
            BookingError::Database(_)
            | BookingError::Corrupt { .. }
            | BookingError::CorruptSlice(_)
            | BookingError::UnknownSlice(_)
            | BookingError::People(_)
            | BookingError::Audit(_)
            | BookingError::Queue(_)
            | BookingError::QueueKey(_) => {
                tracing::error!(%error, "a booking request failed inside the server");
                (StatusCode::SERVICE_UNAVAILABLE, "booking_unavailable")
            }
        };
        Problem::new(status, code, error.to_string())
    }
}
