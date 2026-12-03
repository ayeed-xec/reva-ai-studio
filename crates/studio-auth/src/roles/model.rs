use std::fmt;

use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, Scope};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::persona::Persona;
use crate::user::UserId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub struct RoleId(Uuid);

impl RoleId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    #[must_use]
    pub fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub struct AssignmentId(Uuid);

impl AssignmentId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    #[must_use]
    pub fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, sqlx::Type,
)]
#[serde(try_from = "String", into = "String")]
#[sqlx(transparent)]
pub struct RoleKey(String);

impl RoleKey {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn from_name(name: &str) -> Result<Self, InvalidRoleKey> {
        let mut key = String::with_capacity(name.len());
        for character in name.trim().chars() {
            if character.is_ascii_alphanumeric() {
                key.push(character.to_ascii_lowercase());
            } else if !key.ends_with('_') {
                key.push('_');
            }
        }
        Self::try_from(key.trim_matches('_').to_owned())
    }
}

impl TryFrom<String> for RoleKey {
    type Error = InvalidRoleKey;

    fn try_from(key: String) -> Result<Self, Self::Error> {
        let mut characters = key.chars();
        let starts_with_letter = characters
            .next()
            .is_some_and(|first| first.is_ascii_lowercase());
        let rest_allowed = characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        });
        if starts_with_letter && rest_allowed && (2..=40).contains(&key.len()) {
            Ok(Self(key))
        } else {
            Err(InvalidRoleKey(key))
        }
    }
}

impl From<RoleKey> for String {
    fn from(key: RoleKey) -> Self {
        key.0
    }
}

impl From<Persona> for RoleKey {
    fn from(persona: Persona) -> Self {
        Self(persona.key().to_owned())
    }
}

impl fmt::Display for RoleKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, thiserror::Error)]
#[error(
    "`{0}` is not a role key: use 2 to 40 lowercase letters, digits and underscores, starting with a letter"
)]
pub struct InvalidRoleKey(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "role_scope", rename_all = "lowercase")]
pub enum RoleScope {
    Global,
    Batch,
    Lab,
}

impl RoleScope {
    #[must_use]
    pub fn of(place: Option<Scope>) -> Self {
        match place {
            None => Self::Global,
            Some(Scope::Batch(_)) => Self::Batch,
            Some(Scope::Lab(_)) => Self::Lab,
        }
    }

    pub(crate) fn place(self, id: Option<Uuid>) -> Option<Scope> {
        match (self, id) {
            (Self::Batch, Some(id)) => Some(Scope::Batch(id)),
            (Self::Lab, Some(id)) => Some(Scope::Lab(id)),
            _ => None,
        }
    }
}

pub(crate) fn scope_id(place: Option<Scope>) -> Option<Uuid> {
    match place {
        None => None,
        Some(Scope::Batch(id) | Scope::Lab(id)) => Some(id),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "role_source", rename_all = "lowercase")]
pub enum RoleSource {
    Directory,
    Admin,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum ChangeAction {
    RoleCreated,
    RoleEdited,
    RoleDeleted,
    Assigned,
    Unassigned,
    Expired,
    DirectorySync,
    KeptLastAdmin,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Role {
    pub id: RoleId,
    pub key: RoleKey,
    pub name: String,
    pub description: String,
    pub scope: RoleScope,
    pub builtin: bool,
    pub permissions: Vec<String>,
    pub holders: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RoleDraft {
    pub name: String,
    pub description: String,
    pub scope: RoleScope,
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RoleEdit {
    pub name: String,
    pub description: String,
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonRef {
    pub id: UserId,
    pub display_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldRole {
    pub id: RoleId,
    pub key: RoleKey,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Assignment {
    pub id: AssignmentId,
    pub person: PersonRef,
    pub role: HeldRole,
    pub scope: Option<Scope>,
    pub source: RoleSource,
    pub granted_by: Option<PersonRef>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NewAssignment {
    pub user: UserId,
    pub role: RoleId,
    pub scope: Option<Scope>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NewPerson {
    pub display_name: String,
    pub email: String,
    pub role: RoleId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holders {
    OfRole(RoleId),
    OfPerson(UserId),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoleChange {
    pub id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub actor: Option<PersonRef>,
    pub request_id: String,
    pub action: ChangeAction,
    pub role_id: Option<RoleId>,
    pub role_name: String,
    pub person: Option<PersonRef>,
    pub scope: Option<Scope>,
    pub detail: serde_json::Value,
}

pub struct Actor<'a> {
    pub caller: &'a Caller,
    pub request_id: &'a str,
}

impl Actor<'_> {
    pub(crate) fn user(&self) -> UserId {
        UserId::from_uuid(self.caller.user().as_uuid())
    }
}
