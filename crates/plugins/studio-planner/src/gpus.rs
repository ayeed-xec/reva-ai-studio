pub mod cluster;
pub mod import;
pub mod store;

use serde::{Deserialize, Serialize};

use crate::error::PlannerError;
use crate::settings::PlannerSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuRole {
    StudentLab,
    Research,
    AiAnswers,
    Unassigned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    pub id: String,
    pub share_index: u32,
    pub memory_gb: u32,
    pub in_service: bool,
    pub booked_turns: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub id: String,
    pub node: String,
    pub gpu_index: u32,
    pub memory_gb: u32,
    pub role: GpuRole,
    pub in_service: bool,
    pub shares: Vec<Share>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stranded {
    pub turn: uuid::Uuid,
    pub student: uuid::Uuid,
    pub mentor: uuid::Uuid,
    pub reservation: uuid::Uuid,
    pub title: String,
    pub starts_at: time::OffsetDateTime,
    pub ends_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    pub gpu: Gpu,
    pub stranded: Vec<Stranded>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuForm {
    pub id: String,
    pub node: String,
    pub gpu_index: u32,
    pub memory_gb: u32,
    pub role: GpuRole,
    #[serde(default = "yes")]
    pub in_service: bool,
    #[serde(default)]
    pub override_reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareChange {
    #[serde(default)]
    pub in_service: Option<bool>,
    #[serde(default)]
    pub override_reason: Option<String>,
}

fn yes() -> bool {
    true
}

pub fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit())
        && id.len() <= 32
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl GpuForm {
    pub fn check(&self) -> Result<(), PlannerError> {
        if !valid_id(&self.id) {
            return Err(PlannerError::Invalid(
                "The GPU name must be 1 to 32 lowercase letters, digits or dashes.".to_owned(),
            ));
        }
        if self.node.trim().is_empty() {
            return Err(PlannerError::Invalid(
                "Say which node the GPU is in.".to_owned(),
            ));
        }
        if self.gpu_index > 255 {
            return Err(PlannerError::Invalid(
                "The GPU number on the node must be between 0 and 255.".to_owned(),
            ));
        }
        if self.memory_gb == 0 || self.memory_gb > 4096 {
            return Err(PlannerError::Invalid(
                "GPU memory must be between 1 and 4096 GB.".to_owned(),
            ));
        }
        Ok(())
    }

    pub fn reason(&self) -> Option<&str> {
        reason_of(self.override_reason.as_deref())
    }
}

impl ShareChange {
    pub fn reason(&self) -> Option<&str> {
        reason_of(self.override_reason.as_deref())
    }
}

fn reason_of(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

pub fn planned_shares(
    role: GpuRole,
    memory_gb: u32,
    settings: &PlannerSettings,
) -> Result<Vec<u32>, PlannerError> {
    match role {
        GpuRole::Unassigned => Ok(Vec::new()),
        GpuRole::AiAnswers => Ok(vec![memory_gb]),
        GpuRole::StudentLab | GpuRole::Research => {
            let count = settings.shares_per_lab_gpu;
            if settings.share_gb.saturating_mul(count) > memory_gb {
                return Err(PlannerError::Invalid(format!(
                    "{count} shares of {} GB do not fit in {memory_gb} GB. Lower the share size or the number of shares.",
                    settings.share_gb
                )));
            }
            Ok(vec![settings.share_gb; usize::try_from(count).unwrap_or(0)])
        }
    }
}

pub fn plannable(role: GpuRole, settings: &PlannerSettings) -> bool {
    match role {
        GpuRole::StudentLab => true,
        GpuRole::Research => settings.labs_borrow_research_gpu,
        GpuRole::AiAnswers | GpuRole::Unassigned => false,
    }
}

pub fn share_id(gpu: &str, index: u32) -> String {
    format!("{gpu}-{index}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_gpus_split_into_shares_from_settings() {
        let settings = PlannerSettings::default();
        assert_eq!(
            planned_shares(GpuRole::StudentLab, 96, &settings).ok(),
            Some(vec![24; 4])
        );
        assert_eq!(
            planned_shares(GpuRole::AiAnswers, 96, &settings).ok(),
            Some(vec![96])
        );
        assert!(planned_shares(GpuRole::StudentLab, 80, &settings).is_err());
    }

    #[test]
    fn ids_follow_the_table_rule() {
        assert!(valid_id("lab-a"));
        assert!(!valid_id("-lab"));
        assert!(!valid_id("Lab"));
        assert!(!valid_id(""));
    }
}
