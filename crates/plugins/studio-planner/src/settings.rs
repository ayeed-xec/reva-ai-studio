use serde::{Deserialize, Serialize};

use crate::contract::AiHelp;

pub const SETTINGS_NAME: &str = "planner";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlannerSettings {
    pub share_gb: u32,
    pub shares_per_lab_gpu: u32,
    pub lab_gpus: u32,
    pub research_gpus: u32,
    pub ai_answer_gpus: u32,
    pub approval_threshold_percent: u32,
    pub changeover_minutes: u32,
    pub memory_margin_percent: u32,
    pub time_margin_percent: u32,
    pub gpu_notice_minutes: u32,
    pub missed_turn_minutes: u32,
    pub disconnect_hold_minutes: u32,
    pub labs_borrow_research_gpu: bool,
    pub practice_minutes_per_week: u32,
    pub request_horizon_days: u32,
    pub max_open_requests: u32,
    pub ai_help_default: AiHelp,
    pub mark_ai_cells: bool,
    pub editable_on_cpu_until_due: bool,
    pub attendance_final_after_minutes: u32,
    pub stuck_idle_minutes: u32,
    pub stuck_failed_runs: u32,
    pub stuck_failure_window_minutes: u32,
}

impl Default for PlannerSettings {
    fn default() -> Self {
        Self {
            share_gb: 24,
            shares_per_lab_gpu: 4,
            lab_gpus: 2,
            research_gpus: 1,
            ai_answer_gpus: 1,
            approval_threshold_percent: 85,
            changeover_minutes: 5,
            memory_margin_percent: 20,
            time_margin_percent: 20,
            gpu_notice_minutes: 5,
            missed_turn_minutes: 5,
            disconnect_hold_minutes: 5,
            labs_borrow_research_gpu: false,
            practice_minutes_per_week: 60,
            request_horizon_days: 14,
            max_open_requests: 3,
            ai_help_default: AiHelp::Full,
            mark_ai_cells: true,
            editable_on_cpu_until_due: true,
            attendance_final_after_minutes: 30,
            stuck_idle_minutes: 10,
            stuck_failed_runs: 3,
            stuck_failure_window_minutes: 10,
        }
    }
}

impl PlannerSettings {
    pub fn is_valid(&self) -> bool {
        (1..=100).contains(&self.approval_threshold_percent)
            && self.memory_margin_percent <= 200
            && self.time_margin_percent <= 200
            && self.share_gb > 0
            && self.shares_per_lab_gpu > 0
            && self.changeover_minutes <= 60
            && (1..=180).contains(&self.request_horizon_days)
            && (1..=50).contains(&self.max_open_requests)
            && self.attendance_final_after_minutes <= 24 * 60
            && (1..=120).contains(&self.stuck_idle_minutes)
            && (1..=50).contains(&self.stuck_failed_runs)
            && (1..=120).contains(&self.stuck_failure_window_minutes)
    }

    pub fn lab_shares(&self) -> u32 {
        self.lab_gpus.saturating_mul(self.shares_per_lab_gpu)
    }
}

#[cfg(test)]
mod stuck_tests {
    use super::PlannerSettings;

    #[test]
    fn stuck_thresholds_must_be_in_range() {
        assert!(PlannerSettings::default().is_valid());
        for broken in [
            PlannerSettings {
                stuck_idle_minutes: 0,
                ..PlannerSettings::default()
            },
            PlannerSettings {
                stuck_idle_minutes: 121,
                ..PlannerSettings::default()
            },
            PlannerSettings {
                stuck_failed_runs: 0,
                ..PlannerSettings::default()
            },
            PlannerSettings {
                stuck_failed_runs: 51,
                ..PlannerSettings::default()
            },
            PlannerSettings {
                stuck_failure_window_minutes: 0,
                ..PlannerSettings::default()
            },
        ] {
            assert!(!broken.is_valid(), "{broken:?}");
        }
    }
}
