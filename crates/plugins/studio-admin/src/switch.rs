use std::fmt;

use serde::{Deserialize, Serialize};
use studio_ports::inference::{ModelId, ModelInfo, Tier};
use studio_ports::value::InvalidValue;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::people::{Names, Person};
use crate::store::SwitchRow;

const MAX_NOTE_CHARS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "admin_router_tier", rename_all = "lowercase")]
pub(crate) enum RouterTier {
    Student,
    Researcher,
}

impl RouterTier {
    pub(crate) const ALL: [Self; 2] = [Self::Student, Self::Researcher];

    pub(crate) fn port(self) -> Tier {
        match self {
            Self::Student => Tier::Student,
            Self::Researcher => Tier::Researcher,
        }
    }
}

impl fmt::Display for RouterTier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Student => "student",
            Self::Researcher => "researcher",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "admin_switch_state", rename_all = "lowercase")]
pub(crate) enum SwitchState {
    Requested,
    Completed,
    Withdrawn,
}

impl fmt::Display for SwitchState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Requested => "waiting",
            Self::Completed => "completed",
            Self::Withdrawn => "withdrawn",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Outcome {
    Completed,
    Withdrawn,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum SwitchRefused {
    #[error("Write the {field}; it cannot be empty.")]
    Blank { field: &'static str },
    #[error(
        "The {field} is {length} characters long. Shorten it to {MAX_NOTE_CHARS} characters or fewer."
    )]
    TooLong { field: &'static str, length: usize },
    #[error("{0}")]
    InvalidModel(InvalidValue),
    #[error(
        "The {tier} router does not serve {model} right now, so it cannot be switched away from. Reload the catalogue and choose a model it serves."
    )]
    NotServed { tier: RouterTier, model: ModelId },
    #[error("The {tier} router already serves {model}. Choose a model it does not serve yet.")]
    AlreadyServed { tier: RouterTier, model: ModelId },
    #[error(
        "A switch on the {tier} router is already waiting for the cluster administrator. Mark it completed or withdrawn before requesting another."
    )]
    AlreadyOpen { tier: RouterTier },
    #[error(
        "This switch is already {state}. Only a waiting switch can be marked completed or withdrawn."
    )]
    AlreadyResolved { state: SwitchState },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Note(String);

impl Note {
    pub(crate) fn new(field: &'static str, text: &str) -> Result<Self, SwitchRefused> {
        let text = text.trim();
        let length = text.chars().count();
        if length == 0 {
            return Err(SwitchRefused::Blank { field });
        }
        if length > MAX_NOTE_CHARS {
            return Err(SwitchRefused::TooLong { field, length });
        }
        Ok(Self(text.to_owned()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SwitchForm {
    pub(crate) tier: RouterTier,
    current: Option<String>,
    requested: String,
    reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SwitchRequest {
    pub(crate) tier: RouterTier,
    pub(crate) current: Option<ModelId>,
    pub(crate) requested: ModelId,
    pub(crate) reason: Note,
}

impl SwitchForm {
    pub(crate) fn check(self, served: &[ModelInfo]) -> Result<SwitchRequest, SwitchRefused> {
        let tier = self.tier;
        let reason = Note::new("reason", &self.reason)?;
        let requested = ModelId::new(self.requested.trim()).map_err(SwitchRefused::InvalidModel)?;
        let current = self
            .current
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(ModelId::new)
            .transpose()
            .map_err(SwitchRefused::InvalidModel)?;
        let is_served = |model: &ModelId| served.iter().any(|info| &info.id == model);
        if let Some(model) = current.as_ref().filter(|model| !is_served(model)) {
            return Err(SwitchRefused::NotServed {
                tier,
                model: model.clone(),
            });
        }
        if is_served(&requested) {
            return Err(SwitchRefused::AlreadyServed {
                tier,
                model: requested,
            });
        }
        Ok(SwitchRequest {
            tier,
            current,
            requested,
            reason,
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResolutionForm {
    pub(crate) outcome: Outcome,
    pub(crate) note: String,
}

pub(crate) fn resolve(state: SwitchState, outcome: Outcome) -> Result<SwitchState, SwitchRefused> {
    match state {
        SwitchState::Requested => Ok(match outcome {
            Outcome::Completed => SwitchState::Completed,
            Outcome::Withdrawn => SwitchState::Withdrawn,
        }),
        resolved => Err(SwitchRefused::AlreadyResolved { state: resolved }),
    }
}

#[derive(Clone, Debug, Serialize)]
struct Resolution {
    by: Person,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
    note: String,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct SwitchView {
    id: Uuid,
    tier: RouterTier,
    current: Option<String>,
    requested: String,
    reason: String,
    state: SwitchState,
    requested_by: Person,
    #[serde(with = "time::serde::rfc3339")]
    requested_at: OffsetDateTime,
    resolution: Option<Resolution>,
}

impl SwitchView {
    pub(crate) fn new(row: SwitchRow, names: &Names) -> Self {
        let resolution = match (row.resolved_by, row.resolved_at, row.resolution_note) {
            (Some(by), Some(at), Some(note)) => Some(Resolution {
                by: names.person(by),
                at,
                note,
            }),
            _ => None,
        };
        Self {
            id: row.id,
            tier: row.tier,
            current: row.current_model,
            requested: row.requested_model,
            reason: row.reason,
            state: row.state,
            requested_by: names.person(row.requested_by),
            requested_at: row.created_at,
            resolution,
        }
    }
}

#[cfg(test)]
mod tests {
    use studio_ports::inference::ModelKind;

    use super::*;

    fn served(names: &[&str]) -> Result<Vec<ModelInfo>, InvalidValue> {
        names
            .iter()
            .map(|name| {
                Ok(ModelInfo {
                    id: ModelId::new(*name)?,
                    kind: ModelKind::Chat,
                    vision: false,
                    context_tokens: None,
                })
            })
            .collect()
    }

    fn form(current: Option<&str>, requested: &str) -> SwitchForm {
        SwitchForm {
            tier: RouterTier::Student,
            current: current.map(str::to_owned),
            requested: requested.to_owned(),
            reason: "  Year 3 NLP needs a longer context  ".to_owned(),
        }
    }

    #[test]
    fn accepts_a_switch_from_a_served_model_to_a_new_one() -> Result<(), Box<dyn std::error::Error>>
    {
        let request = form(Some("student-chat-8b"), "student-chat-14b")
            .check(&served(&["student-chat-8b", "student-embed"])?)?;

        assert_eq!(request.current, Some(ModelId::new("student-chat-8b")?));
        assert_eq!(request.requested, ModelId::new("student-chat-14b")?);
        assert_eq!(request.reason.as_str(), "Year 3 NLP needs a longer context");
        Ok(())
    }

    #[test]
    fn treats_a_blank_current_model_as_adding_a_model() -> Result<(), Box<dyn std::error::Error>> {
        let request = form(Some("  "), "student-chat-14b").check(&served(&[])?)?;

        assert_eq!(request.current, None);
        Ok(())
    }

    #[test]
    fn refuses_to_switch_away_from_a_model_the_router_does_not_serve() -> Result<(), InvalidValue> {
        let refused =
            form(Some("retired-model"), "student-chat-14b").check(&served(&["student-chat-8b"])?);

        assert!(matches!(refused, Err(SwitchRefused::NotServed { .. })));
        Ok(())
    }

    #[test]
    fn refuses_a_model_the_router_already_serves() -> Result<(), InvalidValue> {
        let refused =
            form(Some("student-chat-8b"), "student-chat-8b").check(&served(&["student-chat-8b"])?);

        assert!(matches!(refused, Err(SwitchRefused::AlreadyServed { .. })));
        Ok(())
    }

    #[test]
    fn refuses_a_model_name_with_spaces_and_a_blank_reason() -> Result<(), InvalidValue> {
        let spaced = form(None, "student chat").check(&served(&[])?);
        let unexplained = SwitchForm {
            reason: " ".to_owned(),
            ..form(None, "student-chat-14b")
        }
        .check(&served(&[])?);

        assert!(matches!(spaced, Err(SwitchRefused::InvalidModel(_))));
        assert_eq!(unexplained, Err(SwitchRefused::Blank { field: "reason" }));
        Ok(())
    }

    #[test]
    fn refuses_a_reason_longer_than_the_limit() {
        let long = "a".repeat(MAX_NOTE_CHARS + 1);

        assert_eq!(
            Note::new("reason", &long),
            Err(SwitchRefused::TooLong {
                field: "reason",
                length: MAX_NOTE_CHARS + 1
            })
        );
    }

    #[test]
    fn resolves_only_a_waiting_switch() {
        assert_eq!(
            resolve(SwitchState::Requested, Outcome::Completed),
            Ok(SwitchState::Completed)
        );
        assert_eq!(
            resolve(SwitchState::Requested, Outcome::Withdrawn),
            Ok(SwitchState::Withdrawn)
        );
        assert_eq!(
            resolve(SwitchState::Withdrawn, Outcome::Completed),
            Err(SwitchRefused::AlreadyResolved {
                state: SwitchState::Withdrawn
            })
        );
    }
}
