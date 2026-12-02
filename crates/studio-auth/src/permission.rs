use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Permission(&'static str);

impl Permission {
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
}

pub const LABS_OPEN: Permission = Permission::new("labs.open");
pub const LABS_AUTHOR: Permission = Permission::new("labs.author");
pub const LABS_PUBLISH: Permission = Permission::new("labs.publish");
pub const GRADING_SUBMIT: Permission = Permission::new("grading.submit");
pub const GRADING_REVIEW: Permission = Permission::new("grading.review");
pub const GATEWAY_USE: Permission = Permission::new("gateway.use");
pub const GATEWAY_CONFIGURE: Permission = Permission::new("gateway.configure");
pub const NOTEBOOKS_OPEN: Permission = Permission::new("notebooks.open");
pub const CHAT_USE: Permission = Permission::new("chat.use");
pub const BOOKING_BOOK_STUDENT_SLICE: Permission = Permission::new("booking.book_student_slice");
pub const BOOKING_BOOK_RESEARCHER_SLICE: Permission =
    Permission::new("booking.book_researcher_slice");
pub const BOOKING_QUEUE_JOB: Permission = Permission::new("booking.queue_job");
pub const BOOKING_MANAGE: Permission = Permission::new("booking.manage");
pub const PEOPLE_REQUEST_COMPUTE: Permission = Permission::new("people.request_compute");
pub const PEOPLE_ENDORSE_REQUEST: Permission = Permission::new("people.endorse_request");
pub const PEOPLE_APPROVE_REQUEST: Permission = Permission::new("people.approve_request");
pub const FINETUNE_RUN: Permission = Permission::new("finetune.run");
pub const FINETUNE_RUN_RESEARCH: Permission = Permission::new("finetune.run_research");
pub const QUEUE_SUBMIT: Permission = Permission::new("queue.submit");
pub const QUEUE_APPROVE_WINDOW: Permission = Permission::new("queue.approve_window");
pub const MONITORING_VIEW: Permission = Permission::new("monitoring.view");
pub const MONITORING_ACKNOWLEDGE: Permission = Permission::new("monitoring.acknowledge");
pub const PEOPLE_LIST_USERS: Permission = Permission::new("people.list_users");
pub const PEOPLE_MANAGE_COHORTS: Permission = Permission::new("people.manage_cohorts");
pub const PEOPLE_VIEW_OWN_COHORTS: Permission = Permission::new("people.view_own_cohorts");
pub const RELEASES_VIEW: Permission = Permission::new("releases.view");
pub const NOTIFICATIONS_SET_PREFERENCES: Permission =
    Permission::new("notifications.set_preferences");
pub const NOTIFICATIONS_CONFIGURE: Permission = Permission::new("notifications.configure");
pub const SHELL_NAVIGATE: Permission = Permission::new("shell.navigate");
pub const ADMIN_CONFIGURE: Permission = Permission::new("admin.configure");
pub const ADMIN_VIEW_AUDIT: Permission = Permission::new("admin.view_audit");
pub const CLUSTEROPS_READ: Permission = Permission::new("clusterops.read");
pub const CLUSTEROPS_WRITE: Permission = Permission::new("clusterops.write");
pub const CLUSTEROPS_HIGH_RISK: Permission = Permission::new("clusterops.high_risk");
