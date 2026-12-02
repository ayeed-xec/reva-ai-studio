use serde::Serialize;
use studio_extension::manifest::Manifest;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::permissions;

pub const FAILED_POLLS_BEFORE_UNAVAILABLE: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[sqlx(type_name = "extension_state", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum InstallationState {
    WaitingForApproval,
    On,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    Unknown,
    Responding,
    NotResponding,
}

#[derive(Clone, Debug)]
pub struct Installation {
    pub id: Uuid,
    pub manifest: Manifest,
    pub state: InstallationState,
    pub approved: Vec<String>,
    pub failed_polls: u32,
    pub polled_at: Option<OffsetDateTime>,
    pub installed_at: OffsetDateTime,
    pub approved_at: Option<OffsetDateTime>,
}

impl Installation {
    pub fn health(&self) -> Health {
        if self.failed_polls >= FAILED_POLLS_BEFORE_UNAVAILABLE {
            Health::NotResponding
        } else if self.polled_at.is_none() {
            Health::Unknown
        } else {
            Health::Responding
        }
    }

    pub fn is_available(&self) -> bool {
        self.state == InstallationState::On && self.health() != Health::NotResponding
    }

    pub fn approves(&self, permission: &str) -> bool {
        self.approved.iter().any(|approved| approved == permission)
    }

    pub fn audit_label(&self) -> String {
        audit_label(&self.manifest.id)
    }
}

pub fn audit_label(extension_id: &str) -> String {
    format!("ext.{extension_id}")
}

#[derive(Serialize)]
pub struct InstallationView {
    id: Uuid,
    extension_id: String,
    name: String,
    version: String,
    base_url: String,
    state: InstallationState,
    health: Health,
    requested_permissions: Vec<PermissionRequest>,
    approved_permissions: Vec<String>,
    events: Vec<String>,
    schedules: Vec<ScheduleView>,
    pages: Vec<PageView>,
    #[serde(with = "time::serde::rfc3339")]
    installed_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    approved_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
struct PermissionRequest {
    name: String,
    description: &'static str,
}

#[derive(Serialize)]
struct ScheduleView {
    name: String,
    cron: String,
}

#[derive(Serialize)]
struct PageView {
    label: String,
    path: String,
}

impl From<&Installation> for InstallationView {
    fn from(installation: &Installation) -> Self {
        let manifest = &installation.manifest;
        Self {
            id: installation.id,
            extension_id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            base_url: manifest.base_url.clone(),
            state: installation.state,
            health: installation.health(),
            requested_permissions: manifest
                .permissions
                .iter()
                .map(|name| PermissionRequest {
                    name: name.clone(),
                    description: permissions::description(name).unwrap_or_default(),
                })
                .collect(),
            approved_permissions: installation.approved.clone(),
            events: manifest
                .events
                .iter()
                .map(|subscription| subscription.event.clone())
                .collect(),
            schedules: manifest
                .schedules
                .iter()
                .map(|schedule| ScheduleView {
                    name: schedule.name.clone(),
                    cron: schedule.cron.clone(),
                })
                .collect(),
            pages: manifest
                .pages
                .iter()
                .map(|page| PageView {
                    label: page.label.clone(),
                    path: page.path.clone(),
                })
                .collect(),
            installed_at: installation.installed_at,
            approved_at: installation.approved_at,
        }
    }
}

#[derive(Serialize)]
pub struct AddonPage {
    pub extension_id: String,
    pub extension_name: String,
    pub label: String,
    pub section: String,
    pub path: String,
}

#[derive(Serialize)]
pub struct Call {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub method: String,
    pub path: String,
    pub status: Option<u16>,
    pub actor_id: Option<Uuid>,
}
