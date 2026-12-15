//! What the GPU planner makes of a lab experiment's measured memory.

use async_trait::async_trait;
use thiserror::Error;

/// Turns the GPU memory a trial run measured into the seats a lab can offer,
/// using the planner settings the studio is configured with.
///
/// ```
/// use studio_ports::fakes::FixedSeatPlanner;
/// use studio_ports::planning::{SeatPlan, SeatPlanner};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let planner = FixedSeatPlanner::new(|memory_mb| SeatPlan {
///     memory_with_margin_mb: memory_mb,
///     slots_per_student: Some(1),
///     seats: 32,
/// });
/// assert_eq!(planner.plan(4_000).await?.seats, 32);
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait SeatPlanner: Send + Sync {
    /// The seats an experiment that measured `measured_memory_mb` of GPU memory allows.
    async fn plan(&self, measured_memory_mb: u32) -> Result<SeatPlan, PlanningError>;
}

/// How many students the lab GPUs hold for one experiment.
///
/// ```
/// use studio_ports::planning::SeatPlan;
///
/// let plan = SeatPlan { memory_with_margin_mb: 36_000, slots_per_student: None, seats: 0 };
/// assert!(plan.memory_too_high());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeatPlan {
    /// The measured memory with the planner's safety margin added.
    pub memory_with_margin_mb: u32,
    /// Quarter-share slots each student needs, or none when one share is too small.
    pub slots_per_student: Option<u32>,
    /// Students who can hold a GPU seat at once.
    pub seats: u32,
}

impl SeatPlan {
    /// Whether the experiment needs more memory than one GPU share holds.
    #[must_use]
    pub fn memory_too_high(&self) -> bool {
        self.slots_per_student.is_none()
    }
}

/// Why the planner could not answer.
///
/// ```
/// use studio_ports::planning::PlanningError;
///
/// assert!(PlanningError::Unavailable("database down".to_owned()).to_string().contains("database down"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PlanningError {
    /// The planner settings could not be read.
    #[error("the planner settings could not be read: {0}")]
    Unavailable(String),
}
