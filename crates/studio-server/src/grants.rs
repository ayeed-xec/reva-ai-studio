use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use studio_booking::domain::names::{BookingId, Minutes, Pool};
use studio_booking::grants::{Charge, GrantBalance, GrantError};
use studio_plugin::UserId;

pub struct AllowanceGrants {
    student: Minutes,
    researcher: Minutes,
    charges: Mutex<HashMap<BookingId, Charge>>,
}

impl AllowanceGrants {
    pub fn new(student: Minutes, researcher: Minutes) -> Self {
        Self {
            student,
            researcher,
            charges: Mutex::default(),
        }
    }

    fn allowance(&self, pool: Pool) -> Minutes {
        match pool {
            Pool::Student => self.student,
            Pool::Researcher => self.researcher,
        }
    }
}

#[async_trait]
impl GrantBalance for AllowanceGrants {
    async fn remaining(&self, holder: UserId, pool: Pool) -> Result<Minutes, GrantError> {
        let charges = self.charges.lock().unwrap_or_else(PoisonError::into_inner);
        let spent = charges
            .values()
            .filter(|charge| charge.holder == holder && charge.pool == pool)
            .fold(Minutes::ZERO, |total, charge| {
                total.saturating_add(charge.minutes)
            });
        Ok(self.allowance(pool).saturating_sub(spent))
    }

    async fn charge(&self, charge: &Charge) -> Result<(), GrantError> {
        self.charges
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(charge.booking)
            .or_insert(*charge);
        Ok(())
    }
}
