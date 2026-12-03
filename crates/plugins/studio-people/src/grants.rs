use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::requests::Balance;
use crate::store::{self, Totals};

pub struct GrantLedger {
    pool: PgPool,
}

impl GrantLedger {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn remaining_minutes(
        &self,
        student: Uuid,
        now: OffsetDateTime,
    ) -> Result<u32, sqlx::Error> {
        Ok(balance(store::compute_totals(&self.pool, student, now).await?).remaining_minutes)
    }

    pub async fn charge(
        &self,
        booking: Uuid,
        student: Uuid,
        minutes: u32,
        now: OffsetDateTime,
    ) -> Result<(), sqlx::Error> {
        store::insert_charge(
            &self.pool,
            booking,
            student,
            i32::try_from(minutes).unwrap_or(i32::MAX),
            now,
        )
        .await
    }
}

pub(crate) fn balance(totals: Totals) -> Balance {
    let granted = clamp(totals.granted);
    let used = clamp(totals.used);
    Balance {
        granted_minutes: granted,
        used_minutes: used,
        remaining_minutes: granted.saturating_sub(used),
        next_expiry: totals.next_expiry,
    }
}

fn clamp(minutes: i64) -> u32 {
    u32::try_from(minutes.max(0)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_used_beyond_the_grants_leave_nothing_not_a_negative_balance() {
        let left = balance(Totals {
            granted: 120,
            used: 300,
            next_expiry: None,
        });

        assert_eq!(left.remaining_minutes, 0);
        assert_eq!(left.used_minutes, 300);
    }
}
