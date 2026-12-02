use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub struct UserId(Uuid);

impl UserId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}
