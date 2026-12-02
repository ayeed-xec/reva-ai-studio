use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_auth::roles::{self, Holders, RoleError, RoleId};
use studio_plugin::Scope;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::cohort::CohortId;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TeachingRole {
    #[default]
    Teacher,
    TeachingAssistant,
}

impl TeachingRole {
    fn key(self) -> &'static str {
        match self {
            Self::Teacher => "batch_teacher",
            Self::TeachingAssistant => "teaching_assistant",
        }
    }

    pub(crate) fn of(key: &str) -> Option<Self> {
        [Self::Teacher, Self::TeachingAssistant]
            .into_iter()
            .find(|teaching| teaching.key() == key)
    }

    pub(crate) async fn id(self, pool: &PgPool) -> Result<RoleId, RoleError> {
        roles::roles(pool)
            .await?
            .into_iter()
            .find(|role| role.key.as_str() == self.key())
            .map(|role| role.id)
            .ok_or(RoleError::RoleNotFound)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Teacher {
    pub id: Uuid,
    pub display_name: String,
    pub role: TeachingRole,
    #[serde(with = "time::serde::rfc3339::option")]
    pub until: Option<OffsetDateTime>,
}

#[derive(Default, Deserialize)]
pub(crate) struct TeacherDraft {
    #[serde(default)]
    pub role: TeachingRole,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub until: Option<OffsetDateTime>,
}

pub(crate) struct Teachers {
    by_batch: HashMap<Uuid, Vec<Teacher>>,
}

impl Teachers {
    pub(crate) async fn load(pool: &PgPool, now: OffsetDateTime) -> Result<Self, RoleError> {
        let mut by_batch: HashMap<Uuid, Vec<Teacher>> = HashMap::new();
        for role in roles::roles(pool).await? {
            let Some(teaching) = TeachingRole::of(role.key.as_str()) else {
                continue;
            };
            for held in roles::holders(pool, Holders::OfRole(role.id)).await? {
                if let Some(Scope::Batch(batch)) = held.scope
                    && held.expires_at.is_none_or(|end| end > now)
                {
                    by_batch.entry(batch).or_default().push(Teacher {
                        id: held.person.id.as_uuid(),
                        display_name: held.person.display_name,
                        role: teaching,
                        until: held.expires_at,
                    });
                }
            }
        }
        Ok(Self { by_batch })
    }

    pub(crate) fn of(&self, batch: CohortId) -> Vec<Teacher> {
        self.by_batch
            .get(&batch.as_uuid())
            .cloned()
            .unwrap_or_default()
    }
}
