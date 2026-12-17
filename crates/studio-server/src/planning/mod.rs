mod store;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_planner::capacity;
use studio_planner::settings::{PlannerSettings, SETTINGS_NAME};
use studio_ports::planning::{PlanningError, SeatPlan, SeatPlanner};

pub struct PlannerSeats {
    pool: PgPool,
}

impl PlannerSeats {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

pub fn plan(measured_memory_mb: u32, settings: &PlannerSettings) -> SeatPlan {
    let slots = capacity::slots_per_student(measured_memory_mb, settings);
    let with_margin = u64::from(measured_memory_mb)
        * u64::from(settings.memory_margin_percent.saturating_add(100))
        / 100;
    SeatPlan {
        memory_with_margin_mb: u32::try_from(with_margin).unwrap_or(u32::MAX),
        slots_per_student: slots,
        seats: slots.map_or(0, |slots| capacity::seats(settings.lab_shares(), slots)),
    }
}

#[async_trait]
impl SeatPlanner for PlannerSeats {
    async fn plan(&self, measured_memory_mb: u32) -> Result<SeatPlan, PlanningError> {
        let saved = store::settings(&self.pool, SETTINGS_NAME)
            .await
            .map_err(|error| PlanningError::Unavailable(error.to_string()))?;
        let settings = saved
            .and_then(|value| serde_json::from_value::<PlannerSettings>(value).ok())
            .filter(PlannerSettings::is_valid)
            .unwrap_or_default();
        Ok(plan(measured_memory_mb, &settings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_memory_maps_to_32_16_or_8_seats_on_two_lab_gpus() {
        let settings = PlannerSettings::default();

        let small = plan(4_000, &settings);
        let half = plan(9_000, &settings);
        let whole = plan(18_000, &settings);
        let huge = plan(30_000, &settings);

        assert_eq!((small.slots_per_student, small.seats), (Some(1), 32));
        assert_eq!((half.slots_per_student, half.seats), (Some(2), 16));
        assert_eq!((whole.slots_per_student, whole.seats), (Some(4), 8));
        assert!(huge.memory_too_high());
        assert_eq!((huge.seats, huge.memory_with_margin_mb), (0, 36_000));
    }
}
