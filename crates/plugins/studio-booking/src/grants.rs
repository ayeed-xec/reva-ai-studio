use async_trait::async_trait;
use studio_plugin::UserId;

use crate::domain::names::{BookingId, Minutes, Pool};

#[async_trait]
pub trait GrantBalance: Send + Sync {
    async fn remaining(&self, holder: UserId, pool: Pool) -> Result<Minutes, GrantError>;

    async fn charge(&self, charge: &Charge) -> Result<(), GrantError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Charge {
    pub booking: BookingId,
    pub holder: UserId,
    pub pool: Pool,
    pub minutes: Minutes,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GrantError {
    #[error("the GPU hour balance could not be read ({0}); try again in a minute")]
    Unavailable(String),
}
