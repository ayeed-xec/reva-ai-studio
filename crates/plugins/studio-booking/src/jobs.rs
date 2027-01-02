use std::sync::Arc;

use serde::{Deserialize, Serialize};
use studio_plugin::{IdempotencyKey, InvalidIdempotencyKey, Job, JobHandler, PluginState};
use time::OffsetDateTime;

use crate::desk::Desk;
use crate::error::BookingError;
use crate::reconcile;
use crate::{cards, clock};

#[derive(Debug, Serialize, Deserialize)]
pub struct ApplyTimeRules {}

impl Job for ApplyTimeRules {
    const KIND: &'static str = "booking.apply_time_rules";
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Reconcile {}

impl Job for Reconcile {
    const KIND: &'static str = "booking.reconcile";
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TendCards {}

impl Job for TendCards {
    const KIND: &'static str = "booking.tend_cards";
}

pub fn minute_key(now: OffsetDateTime) -> Result<IdempotencyKey, InvalidIdempotencyKey> {
    IdempotencyKey::new(format!("minute-{}", now.unix_timestamp().div_euclid(60)))
}

pub fn handlers(desk: &Arc<Desk>) -> Vec<JobHandler> {
    let clock_desk = Arc::clone(desk);
    let reconcile_desk = Arc::clone(desk);
    let cards_desk = Arc::clone(desk);
    let lends_cards = desk.cards.is_some();
    let tend_cards = JobHandler::new(move |_: TendCards, state: PluginState| {
        let desk = Arc::clone(&cards_desk);
        async move {
            let changed = cards::tend(&desk, state.db.pool(), state.clock.now()).await?;
            tracing::info!(?changed, "GPU cards tended");
            Ok::<(), BookingError>(())
        }
    })
    .also_while_off();
    vec![
        if lends_cards {
            tend_cards.every_minute()
        } else {
            tend_cards
        },
        JobHandler::new(move |_: ApplyTimeRules, state: PluginState| {
            let desk = Arc::clone(&clock_desk);
            async move {
                let run =
                    clock::apply_time_rules(&desk, state.db.pool(), state.clock.now()).await?;
                tracing::info!(?run, "booking time rules applied");
                Ok::<(), BookingError>(())
            }
        })
        .also_while_off()
        .every_minute(),
        JobHandler::new(move |_: Reconcile, state: PluginState| {
            let desk = Arc::clone(&reconcile_desk);
            async move {
                let drift = reconcile::reconcile(&desk, state.db.pool(), state.clock.now()).await?;
                tracing::info!(
                    drift = drift.len(),
                    "GPU slices reconciled with the cluster"
                );
                Ok::<(), BookingError>(())
            }
        })
        .every_minute(),
    ]
}
