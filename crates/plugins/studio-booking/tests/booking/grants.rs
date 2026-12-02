use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use studio_booking::domain::names::{BookingId, Minutes, Pool};
use studio_booking::grants::{Charge, GrantBalance, GrantError};
use studio_plugin::UserId;

#[derive(Default)]
pub struct InMemoryGrants {
    ledger: Mutex<Ledger>,
}

#[derive(Default)]
struct Ledger {
    granted: HashMap<(UserId, Pool), Minutes>,
    charges: BTreeMap<BookingId, Charge>,
}

impl InMemoryGrants {
    pub fn grant(&self, holder: UserId, pool: Pool, minutes: Minutes) {
        let mut ledger = self.lock();
        let granted = ledger.granted.entry((holder, pool)).or_default();
        *granted = granted.saturating_add(minutes);
    }

    pub fn charged(&self, booking: BookingId) -> Option<Minutes> {
        self.lock()
            .charges
            .get(&booking)
            .map(|charge| charge.minutes)
    }

    fn lock(&self) -> MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl GrantBalance for InMemoryGrants {
    async fn remaining(&self, holder: UserId, pool: Pool) -> Result<Minutes, GrantError> {
        let ledger = self.lock();
        let charged = ledger
            .charges
            .values()
            .filter(|charge| charge.holder == holder && charge.pool == pool)
            .fold(Minutes::ZERO, |total, charge| {
                total.saturating_add(charge.minutes)
            });
        Ok(ledger
            .granted
            .get(&(holder, pool))
            .copied()
            .unwrap_or_default()
            .saturating_sub(charged))
    }

    async fn charge(&self, charge: &Charge) -> Result<(), GrantError> {
        self.lock().charges.entry(charge.booking).or_insert(*charge);
        Ok(())
    }
}
