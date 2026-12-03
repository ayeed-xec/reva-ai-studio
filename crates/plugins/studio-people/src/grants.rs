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
        let minutes = i32::try_from(minutes).unwrap_or(i32::MAX);
        let mut transaction = self.pool.begin().await?;
        if store::insert_charge(&mut *transaction, booking, student, minutes, now).await? {
            store::lock_grants(&mut *transaction, student, now).await?;
            let open = store::open_grants(&mut *transaction, student, now).await?;
            for (request, taken) in allocate(minutes, &open) {
                store::insert_charge_part(&mut *transaction, booking, request, taken).await?;
            }
        }
        transaction.commit().await
    }
}

pub(crate) struct OpenGrant {
    pub(crate) id: Uuid,
    pub(crate) free: i32,
}

fn allocate(minutes: i32, open: &[OpenGrant]) -> Vec<(Uuid, i32)> {
    let mut left = minutes;
    let mut parts = Vec::new();
    for grant in open {
        if left <= 0 {
            break;
        }
        let taken = left.min(grant.free);
        if taken > 0 {
            parts.push((grant.id, taken));
            left -= taken;
        }
    }
    parts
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
    fn a_charge_uses_the_grant_that_expires_first_and_spills_into_the_next() {
        let first = Uuid::from_u128(1);
        let second = Uuid::from_u128(2);
        let open = [
            OpenGrant {
                id: first,
                free: 30,
            },
            OpenGrant {
                id: second,
                free: 120,
            },
        ];

        assert_eq!(allocate(90, &open), vec![(first, 30), (second, 60)]);
        assert_eq!(allocate(20, &open), vec![(first, 20)]);
        assert_eq!(allocate(500, &open), vec![(first, 30), (second, 120)]);
        assert_eq!(allocate(0, &open), Vec::new());
    }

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
