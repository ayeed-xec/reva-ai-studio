use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use studio_booking::domain::names::{BookingId, Minutes, Pool};
use studio_booking::grants::{Charge, GrantBalance, GrantError};
use studio_people::GrantLedger;
use studio_plugin::{Clock, UserId};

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

pub struct ApprovedGrants {
    ledger: GrantLedger,
    clock: Arc<dyn Clock>,
    researcher: AllowanceGrants,
}

impl ApprovedGrants {
    pub fn new(ledger: GrantLedger, clock: Arc<dyn Clock>, researcher: Minutes) -> Self {
        Self {
            ledger,
            clock,
            researcher: AllowanceGrants::new(Minutes::ZERO, researcher),
        }
    }
}

#[async_trait]
impl GrantBalance for ApprovedGrants {
    async fn remaining(&self, holder: UserId, pool: Pool) -> Result<Minutes, GrantError> {
        match pool {
            Pool::Student => self
                .ledger
                .remaining_minutes(holder.as_uuid(), self.clock.now())
                .await
                .map(Minutes::new)
                .map_err(|error| GrantError::Unavailable(error.to_string())),
            Pool::Researcher => self.researcher.remaining(holder, pool).await,
        }
    }

    async fn charge(&self, charge: &Charge) -> Result<(), GrantError> {
        match charge.pool {
            Pool::Student => self
                .ledger
                .charge(
                    charge.booking.as_uuid(),
                    charge.holder.as_uuid(),
                    charge.minutes.get(),
                    self.clock.now(),
                )
                .await
                .map_err(|error| GrantError::Unavailable(error.to_string())),
            Pool::Researcher => self.researcher.charge(charge).await,
        }
    }
}
