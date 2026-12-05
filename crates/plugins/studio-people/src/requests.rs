use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) const PENDING: &str = "pending";
pub(crate) const ENDORSED: &str = "endorsed";
pub(crate) const APPROVED: &str = "approved";
pub(crate) const DECLINED: &str = "declined";

const MAX_REQUEST_HOURS: u32 = 100;
const MAX_GRANT_HOURS: u32 = 200;
const MAX_REASON_CHARS: usize = 500;
const MAX_NOTE_CHARS: usize = 300;
const SLICE_SIZES_GB: [u16; 2] = [24, 48];
const MINUTES_PER_HOUR: u32 = 60;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum InvalidRequest {
    #[error(
        "Ask for at least 1 hour and at most {MAX_REQUEST_HOURS} hours; {0} is outside that range."
    )]
    HoursOutOfRange(u32),
    #[error("Choose a GPU share of 24 GB or 48 GB; {0} GB is not offered.")]
    UnknownSlice(u16),
    #[error("Tell the AI Lab administrators what the hours are for, in a sentence or two.")]
    BlankReason,
    #[error("The reason is longer than {MAX_REASON_CHARS} characters. Shorten it.")]
    ReasonTooLong,
    #[error(
        "Approve at least 1 hour and at most {MAX_GRANT_HOURS} hours; {0} is outside that range."
    )]
    GrantOutOfRange(u32),
    #[error("Choose an expiry date in the future so the hours can be used.")]
    ExpiryInThePast,
    #[error("The note is longer than {MAX_NOTE_CHARS} characters. Shorten it.")]
    NoteTooLong,
}

#[derive(Deserialize)]
pub(crate) struct RequestDraft {
    hours: u32,
    slice_gb: u16,
    reason: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NewRequest {
    pub minutes: i32,
    pub slice_gb: i16,
    pub reason: String,
}

impl TryFrom<RequestDraft> for NewRequest {
    type Error = InvalidRequest;

    fn try_from(draft: RequestDraft) -> Result<Self, Self::Error> {
        if !(1..=MAX_REQUEST_HOURS).contains(&draft.hours) {
            return Err(InvalidRequest::HoursOutOfRange(draft.hours));
        }
        if !SLICE_SIZES_GB.contains(&draft.slice_gb) {
            return Err(InvalidRequest::UnknownSlice(draft.slice_gb));
        }
        let reason = draft
            .reason
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if reason.is_empty() {
            return Err(InvalidRequest::BlankReason);
        }
        if reason.chars().count() > MAX_REASON_CHARS {
            return Err(InvalidRequest::ReasonTooLong);
        }
        Ok(Self {
            minutes: minutes_of(draft.hours),
            slice_gb: i16::try_from(draft.slice_gb).unwrap_or(i16::MAX),
            reason,
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct ApprovalDraft {
    hours: u32,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Approval {
    pub minutes: i32,
    pub expires_at: OffsetDateTime,
    pub note: Option<String>,
}

impl ApprovalDraft {
    pub(crate) fn check(self, now: OffsetDateTime) -> Result<Approval, InvalidRequest> {
        if !(1..=MAX_GRANT_HOURS).contains(&self.hours) {
            return Err(InvalidRequest::GrantOutOfRange(self.hours));
        }
        if self.expires_at <= now {
            return Err(InvalidRequest::ExpiryInThePast);
        }
        Ok(Approval {
            minutes: minutes_of(self.hours),
            expires_at: self.expires_at,
            note: clean_note(self.note)?,
        })
    }
}

#[derive(Default, Deserialize)]
pub(crate) struct DeclineDraft {
    #[serde(default)]
    note: Option<String>,
}

impl DeclineDraft {
    pub(crate) fn check(self) -> Result<Option<String>, InvalidRequest> {
        clean_note(self.note)
    }
}

fn clean_note(note: Option<String>) -> Result<Option<String>, InvalidRequest> {
    let note = note
        .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|text| !text.is_empty());
    if note
        .as_ref()
        .is_some_and(|text| text.chars().count() > MAX_NOTE_CHARS)
    {
        return Err(InvalidRequest::NoteTooLong);
    }
    Ok(note)
}

fn minutes_of(hours: u32) -> i32 {
    i32::try_from(hours * MINUTES_PER_HOUR).unwrap_or(i32::MAX)
}

#[derive(Debug, Serialize)]
pub(crate) struct RequestView {
    pub id: Uuid,
    pub student_id: Uuid,
    pub student_name: String,
    pub batch: Option<String>,
    pub needs_support: bool,
    pub hours: u32,
    pub slice_gb: u16,
    pub reason: String,
    pub status: String,
    #[serde(with = "time::serde::rfc3339")]
    pub requested_at: OffsetDateTime,
    pub endorsed_by: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub endorsed_at: Option<OffsetDateTime>,
    pub granted_hours: Option<u32>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
    pub decision_note: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Balance {
    pub granted_minutes: u32,
    pub used_minutes: u32,
    pub remaining_minutes: u32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub next_expiry: Option<OffsetDateTime>,
}

#[derive(Serialize)]
pub(crate) struct MyGrants {
    pub balance: Balance,
    pub requests: Vec<RequestView>,
}

#[derive(Serialize)]
pub(crate) struct RequestList {
    pub requests: Vec<RequestView>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(hours: u32, slice_gb: u16, reason: &str) -> RequestDraft {
        RequestDraft {
            hours,
            slice_gb,
            reason: reason.to_owned(),
        }
    }

    #[test]
    fn a_request_is_stored_in_minutes_with_its_reason_tidied() {
        assert_eq!(
            NewRequest::try_from(draft(5, 24, "  Fine-tune   my\nmodel ")),
            Ok(NewRequest {
                minutes: 300,
                slice_gb: 24,
                reason: "Fine-tune my model".to_owned(),
            })
        );
    }

    #[test]
    fn a_request_outside_the_offered_choices_is_refused_in_plain_words() {
        assert_eq!(
            NewRequest::try_from(draft(0, 24, "x")),
            Err(InvalidRequest::HoursOutOfRange(0))
        );
        assert_eq!(
            NewRequest::try_from(draft(5, 16, "x")),
            Err(InvalidRequest::UnknownSlice(16))
        );
        assert_eq!(
            NewRequest::try_from(draft(5, 24, "   ")),
            Err(InvalidRequest::BlankReason)
        );
    }

    #[test]
    fn an_approval_must_expire_after_now() {
        let now = OffsetDateTime::UNIX_EPOCH;
        let late = ApprovalDraft {
            hours: 4,
            expires_at: now,
            note: None,
        };

        assert_eq!(late.check(now), Err(InvalidRequest::ExpiryInThePast));
    }
}
