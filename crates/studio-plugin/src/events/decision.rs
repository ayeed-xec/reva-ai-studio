use std::collections::BTreeMap;

use super::NotificationRequested;
use crate::{Event, UserId};

/// A decision a person is told about by email, or in the app when no mail server is set up.
///
/// ```
/// use studio_plugin::UserId;
/// use studio_plugin::events::{Decision, DecisionKind};
/// use uuid::Uuid;
///
/// let notice = Decision {
///     recipient: UserId::from_uuid(Uuid::nil()),
///     kind: DecisionKind::ReservationApproved,
///     reference: "reservation-7".to_owned(),
///     what: "GPU reservation for Monday 10:00".to_owned(),
///     detail: "Your reservation is confirmed.".to_owned(),
/// }
/// .notice();
///
/// assert_eq!(notice.topic, "decisions.reservation_approved");
/// assert_eq!(notice.facts["what"], "GPU reservation for Monday 10:00");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecisionKind {
    ReservationApproved,
    ReservationDeclined,
    ReservationCancelled,
    BlockCreated,
    PracticeApproved,
    PracticeDeclined,
    TurnSoon,
    SeatGivenAway,
    BatchJoinAdded,
    BatchJoinDeclined,
    GradesReleased,
    MentorMessage,
    TurnMoved,
    TurnStranded,
}

impl DecisionKind {
    pub const ALL: [Self; 14] = [
        Self::ReservationApproved,
        Self::ReservationDeclined,
        Self::ReservationCancelled,
        Self::BlockCreated,
        Self::PracticeApproved,
        Self::PracticeDeclined,
        Self::TurnSoon,
        Self::SeatGivenAway,
        Self::BatchJoinAdded,
        Self::BatchJoinDeclined,
        Self::GradesReleased,
        Self::MentorMessage,
        Self::TurnMoved,
        Self::TurnStranded,
    ];

    /// The notification template the decision is written with.
    #[must_use]
    pub const fn topic(self) -> &'static str {
        match self {
            Self::ReservationApproved => "decisions.reservation_approved",
            Self::ReservationDeclined => "decisions.reservation_declined",
            Self::ReservationCancelled => "decisions.reservation_cancelled",
            Self::BlockCreated => "decisions.block_created",
            Self::PracticeApproved => "decisions.practice_approved",
            Self::PracticeDeclined => "decisions.practice_declined",
            Self::TurnSoon => "decisions.turn_soon",
            Self::SeatGivenAway => "decisions.seat_given_away",
            Self::BatchJoinAdded => "decisions.batch_join_added",
            Self::BatchJoinDeclined => "decisions.batch_join_declined",
            Self::GradesReleased => "decisions.grades_released",
            Self::MentorMessage => "decisions.mentor_message",
            Self::TurnMoved => "decisions.turn_moved",
            Self::TurnStranded => "decisions.turn_stranded",
        }
    }
}

/// The one way a plugin tells a person about a decision.
///
/// Publish [`Decision::notice`] with `PluginState::publish`; the notifications plugin mails
/// it, or keeps it in the person's in-app messages when mail cannot be sent. Publishing never
/// fails the action that made the decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    /// Who is told.
    pub recipient: UserId,
    /// What was decided.
    pub kind: DecisionKind,
    /// What the decision is about, unique for the recipient and kind, such as a reservation id.
    pub reference: String,
    /// A short name for the thing decided on, such as `GPU reservation for Monday 10:00`.
    pub what: String,
    /// One or two sentences on what happens next.
    pub detail: String,
}

impl Decision {
    #[must_use]
    pub fn notice(self) -> NotificationRequested {
        NotificationRequested {
            recipient: self.recipient,
            topic: self.kind.topic(),
            reference: self.reference,
            facts: BTreeMap::from([("what", self.what), ("detail", self.detail)]),
        }
    }
}

/// An administrator turned off a person's account.
///
/// Sessions end with the change itself. The gateway revokes the person's access keys and lab
/// tokens and the notebooks plugin stops their notebook server. Their work is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountDisabled {
    /// Whose account was turned off.
    pub user: UserId,
}

impl Event for AccountDisabled {
    const NAME: &'static str = "accounts.disabled";
}

/// The background jobs queued in the same transaction that turns an account off, one per
/// plugin that must clean up after it. Each carries a [`DisabledAccountJob`] payload and is
/// retried by the job runner until it succeeds, so the clean-up happens even if the
/// [`AccountDisabled`] event is lost.
pub const DISABLED_ACCOUNT_JOBS: [&str; 3] = [
    REVOKE_GATEWAY_ACCESS_JOB,
    STOP_NOTEBOOKS_JOB,
    STOP_REPORT_MAIL_JOB,
];

/// Revokes the person's gateway access keys and lab tokens.
pub const REVOKE_GATEWAY_ACCESS_JOB: &str = "gateway.revoke_disabled_account";
/// Stops the person's notebook server and records the end of their GPU use.
pub const STOP_NOTEBOOKS_JOB: &str = "notebooks.stop_disabled_account";
/// Stops mailing the person the weekly report.
pub const STOP_REPORT_MAIL_JOB: &str = "insights.forget_disabled_account";

/// The payload of each job in [`DISABLED_ACCOUNT_JOBS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DisabledAccountJob {
    /// Whose account was turned off.
    pub user: UserId,
}
