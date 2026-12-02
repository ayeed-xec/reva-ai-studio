use std::collections::HashMap;

use serde::Serialize;
use sqlx::PgPool;
use studio_auth::error::AuthError;
use studio_auth::service;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Person {
    pub(crate) id: Uuid,
    pub(crate) display_name: Option<String>,
}

pub(crate) struct Names(HashMap<Uuid, String>);

impl Names {
    pub(crate) async fn load(pool: &PgPool) -> Result<Self, AuthError> {
        Ok(Self(
            service::users(pool)
                .await?
                .into_iter()
                .map(|user| (user.id.as_uuid(), user.display_name))
                .collect(),
        ))
    }

    pub(crate) fn person(&self, id: Uuid) -> Person {
        Person {
            id,
            display_name: self.0.get(&id).cloned(),
        }
    }

    pub(crate) fn everyone(&self) -> Vec<Person> {
        let mut people: Vec<Person> = self.0.keys().map(|&id| self.person(id)).collect();
        people.sort_by(|left, right| left.display_name.cmp(&right.display_name));
        people
    }
}
