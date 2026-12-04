use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use studio_booking::aidaptiv::{AccountError, ClusterAccount, ClusterAccounts, Standing};
use studio_plugin::UserId;

#[derive(Default)]
pub struct FixedAccounts {
    standings: Mutex<HashMap<UserId, Standing>>,
}

impl FixedAccounts {
    pub fn set(&self, holder: UserId, standing: Standing) {
        self.standings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(holder, standing);
    }

    pub fn with_cluster_access(&self, holder: UserId, username: &str, rancher_user: &str) {
        self.set(
            holder,
            Standing::Ready(ClusterAccount {
                rancher_user: rancher_user.to_owned(),
                username: username.to_owned(),
            }),
        );
    }
}

#[async_trait]
impl ClusterAccounts for FixedAccounts {
    async fn standing(&self, holder: UserId) -> Result<Standing, AccountError> {
        Ok(self
            .standings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&holder)
            .cloned()
            .unwrap_or(Standing::NotResearcher))
    }
}
