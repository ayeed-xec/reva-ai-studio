use async_trait::async_trait;

use crate::planning::{PlanningError, SeatPlan, SeatPlanner};

type Plan = Box<dyn Fn(u32) -> SeatPlan + Send + Sync>;

/// A seat planner that answers from a function instead of the planner settings.
///
/// ```
/// use studio_ports::fakes::FixedSeatPlanner;
/// use studio_ports::planning::{SeatPlan, SeatPlanner};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let planner = FixedSeatPlanner::new(|_| SeatPlan { memory_with_margin_mb: 0, slots_per_student: None, seats: 0 });
/// assert!(planner.plan(50_000).await?.memory_too_high());
/// # Ok(())
/// # }
/// ```
pub struct FixedSeatPlanner {
    plan: Plan,
}

impl FixedSeatPlanner {
    /// A planner that answers every measurement with what `plan` returns for it.
    #[must_use]
    pub fn new(plan: impl Fn(u32) -> SeatPlan + Send + Sync + 'static) -> Self {
        Self {
            plan: Box::new(plan),
        }
    }
}

#[async_trait]
impl SeatPlanner for FixedSeatPlanner {
    async fn plan(&self, measured_memory_mb: u32) -> Result<SeatPlan, PlanningError> {
        Ok((self.plan)(measured_memory_mb))
    }
}
