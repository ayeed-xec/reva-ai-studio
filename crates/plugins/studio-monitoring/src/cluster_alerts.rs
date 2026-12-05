use async_trait::async_trait;

const ALWAYS_FIRING: &str = "Watchdog";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterAlert {
    pub name: String,
    pub severity: Option<String>,
    pub summary: Option<String>,
    pub since: Option<String>,
}

#[async_trait]
pub trait ClusterAlerts: Send + Sync {
    async fn firing(&self) -> Result<Vec<ClusterAlert>, String>;
}

pub(crate) fn worth_showing(alert: &ClusterAlert) -> bool {
    alert.name != ALWAYS_FIRING
}
