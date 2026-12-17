use std::sync::Arc;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_planner::contract::TurnState;
use studio_planner::directory::Directory;
use studio_planner::seat_jobs;
use studio_planner::seats::store;
use studio_ports::seats::{SeatEvent, SeatState, SeatTurn, SeatView, Seats, SeatsError};
use time::OffsetDateTime;
use uuid::Uuid;

pub struct PlannerSeats {
    pool: PgPool,
    directory: Arc<dyn Directory>,
}

impl PlannerSeats {
    pub fn new(pool: PgPool, directory: Arc<dyn Directory>) -> Self {
        Self { pool, directory }
    }
}

fn failed(error: impl std::fmt::Display) -> SeatsError {
    SeatsError(error.to_string())
}

#[async_trait]
impl Seats for PlannerSeats {
    async fn seen(
        &self,
        student: Uuid,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<SeatView, SeatsError> {
        let found = store::seen(&self.pool, self.directory.as_ref(), student, lab, now)
            .await
            .map_err(failed)?;
        if found.turn.is_some() {
            seat_jobs::keep_ticking(&self.pool, seat_jobs::next_minute(now))
                .await
                .map_err(failed)?;
        }
        Ok(SeatView {
            turn: found.turn.and_then(|turn| {
                let state = match turn.state {
                    TurnState::Planned => SeatState::Planned,
                    TurnState::Notified => SeatState::Notified,
                    TurnState::Active => SeatState::Active,
                    _ => return None,
                };
                Some(SeatTurn {
                    id: turn.id,
                    starts_at: turn.starts_at,
                    ends_at: turn.ends_at,
                    state,
                    gpu_gb: turn.gpu_gb,
                })
            }),
            lab_ends_at: found.lab_ends_at,
            waiting: found.waiting,
            notice_minutes: found.settings.gpu_notice_minutes,
            editable_on_cpu_until_due: found.settings.editable_on_cpu_until_due,
        })
    }

    async fn holds_active(
        &self,
        student: Uuid,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<bool, SeatsError> {
        store::holds_active(&self.pool, student, lab, now)
            .await
            .map_err(failed)
    }

    async fn give_back(
        &self,
        student: Uuid,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<bool, SeatsError> {
        store::give_back(&self.pool, student, lab, now)
            .await
            .map_err(failed)
    }

    async fn wait(
        &self,
        student: Uuid,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<bool, SeatsError> {
        store::wait(&self.pool, student, lab, now)
            .await
            .map_err(failed)
    }

    async fn record(
        &self,
        turn: Uuid,
        event: SeatEvent,
        now: OffsetDateTime,
    ) -> Result<(), SeatsError> {
        let kind = match event {
            SeatEvent::MemoryExceeded => "memory_exceeded",
            SeatEvent::Stopped => "stopped",
        };
        store::record(&self.pool, turn, kind, now)
            .await
            .map_err(failed)
    }
}
